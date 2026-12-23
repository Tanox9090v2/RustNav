# RustNav

**Français** · [English](README.en.md)

Navigateur web libre écrit en Rust, à l'interface inspirée de Google Chrome. Créé par **[Tanox9090](https://github.com/Tanox9090v2)**.

RustNav fonctionne **en local** : pas de compte, pas de synchronisation, pas de cloud, pas de télémétrie.

![Nouvel onglet](docs/newtab-fr.png)
![Paramètres](docs/settings-fr.png)

## Télécharger

[Dernière version](https://github.com/Tanox9090v2/RustNav/releases/latest) — Windows (installateur ou exécutable seul) et Linux x86_64 (`.deb` ou binaire).

L'installateur Windows est signé avec un certificat auto-signé : SmartScreen peut afficher un avertissement au premier lancement (« Informations complémentaires » › « Exécuter quand même »).

## Fonctionnalités

- Onglets, onglets privés, groupes permanents, gel des onglets pour libérer la RAM, restauration de session
- Favoris, historique, téléchargements, moteurs de recherche personnalisables
- Import depuis Chrome, Edge, Brave, Vivaldi, Opera, Firefox, Floorp, Zen, LibreWolf, Waterfox ; fichiers HTML de favoris et CSV de mots de passe
- Mots de passe, historique et sessions chiffrés (AES-256, clé protégée par Windows) ; code Windows pour afficher ou exporter un mot de passe
- Clés d'accès (passkeys) via Windows Hello, protection Microsoft Defender SmartScreen
- Extensions du Chrome Web Store (Windows) et blocage des publicités (uBlock Origin Lite)
- Assistant IA facultatif, avec votre propre clé ou un modèle local (Ollama, LM Studio), désactivable
- 9 thèmes, couleurs libres, Liquid Glass
- Interface en français, anglais, espagnol et allemand (Paramètres › Apparence)

## Services contactés

En dehors des sites que vous visitez : votre moteur de recherche (suggestions), le Chrome Web Store (extensions, uBlock Origin Lite), SmartScreen, GitHub (mises à jour, désactivable) et le fournisseur d'IA que vous configurez.

## Compiler

```sh
cargo build --release
```

- Windows : WebView2 Runtime (présent sur Windows 10/11 à jour).
- Linux : `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev`, ou `sh packaging/linux/build-in-docker.sh`.
- macOS : scripts fournis dans `packaging/macos`, non testés.

## Licence

[MIT](LICENSE) © 2026 Tanox9090. Projet indépendant, non affilié à Google ; Chrome est une marque de Google LLC.
