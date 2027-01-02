# RustNav

**Français** · [English](README.en.md)

Navigateur web libre écrit en Rust, à l'interface inspirée de Google Chrome. Créé par **[Tanox9090](https://github.com/Tanox9090v2)**.

RustNav fonctionne **en local** : pas de compte, pas de synchronisation, pas de cloud, pas de télémétrie.

![Nouvel onglet](docs/newtab-fr.png)
![Paramètres](docs/settings-fr.png)

Cette page distribue l'édition locale. Une édition avec compte et synchronisation facultatifs est proposée sur [rustnav.tanox.fr](https://rustnav.tanox.fr).

## Télécharger — version 0.9.2

| Système | Fichiers |
|---|---|
| Windows — toutes architectures | [installateur](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-Setup-0.9.2-windows-universal.exe) |
| Windows x64 | [installateur](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-Setup-0.9.2-windows-x64.exe) · [portable](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-windows-x64-portable.zip) |
| Windows x86 (32 bits) | [installateur](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-Setup-0.9.2-windows-x86.exe) · [portable](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-windows-x86-portable.zip) |
| Windows ARM64 | [installateur](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-Setup-0.9.2-windows-arm64.exe) · [portable](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-windows-arm64-portable.zip) |
| macOS Apple Silicon + Intel | [.zip](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-macos-universal.zip) |
| macOS Apple Silicon | [.zip](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-macos-arm64.zip) |
| macOS Intel | [.zip](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-macos-x64.zip) |
| Linux x64 | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/rustnav_0.9.2_amd64.deb) · [binaire](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-linux-x64) |
| Linux x86 (32 bits) | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/rustnav_0.9.2_i386.deb) · [binaire](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-linux-x86) |
| Linux ARM64, Raspberry Pi OS 64-bit | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/rustnav_0.9.2_arm64.deb) · [binaire](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-linux-arm64) |
| Linux ARMv7, Raspberry Pi OS 32-bit | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/rustnav_0.9.2_armhf.deb) · [binaire](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-linux-armv7) |
| Android 7+ | [.apk](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-android.apk) |
| iPhone / iPad (iOS 15+) | [.ipa](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.2/RustNav-0.9.2-ios-unsigned.ipa) |

Toutes les versions : [Releases](https://github.com/Tanox9090v2/RustNav/releases).

- **Windows** : l'installateur est signé avec un certificat auto-signé, SmartScreen peut avertir (« Informations complémentaires » › « Exécuter quand même »).
- **Portable** : décompressez et lancez `rustnav.exe` ; les données restent dans `RustNavData`, à côté. Les mots de passe et l'historique chiffrés sont liés au compte Windows : ils ne s'ouvrent pas sur un autre PC.
- **macOS** : application non notariée, clic droit › Ouvrir au premier lancement.
- **iPhone / iPad** : l'IPA n'est pas signée ; installez-la avec [AltStore](https://altstore.io) ou Sideloadly.
- **Android et iOS** sont une édition mobile simplifiée (onglets, favoris, historique, moteurs de recherche) : pas d'extensions, d'assistant IA ni de gestionnaire de mots de passe.
- Les versions macOS, iOS, ARM et 32 bits sont compilées automatiquement et n'ont pas été testées sur de vrais appareils.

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

En dehors des sites que vous visitez : votre moteur de recherche (suggestions), le Chrome Web Store (extensions, uBlock Origin Lite), Google Traduction (seulement quand vous demandez une traduction), SmartScreen, GitHub (mises à jour, désactivable) et le fournisseur d'IA que vous configurez.

## Compiler

```sh
cargo build --release
```

- Windows : WebView2 Runtime (présent sur Windows 10/11 à jour).
- Linux : `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev`, ou `sh packaging/linux/build-in-docker.sh`.
- macOS : `cargo build --release`, puis `sh packaging/macos/make-app.sh`.
- Android : `sh mobile/android/build.sh` (JDK 17+ et SDK Android). iOS : `sh mobile/ios/build.sh` (macOS et Xcode).
- Toutes les plateformes : workflow [`build.yml`](.github/workflows/build.yml).

## Licence

[MIT](LICENSE) © 2026 Tanox9090. Projet indépendant, non affilié à Google ; Chrome est une marque de Google LLC.

---

## ☕ Soutenir / Support (Buy Me a Coffee)

[![Buy Me a Coffee — 1€](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-PayPal%201%E2%82%AC-FFDD00?style=for-the-badge&logo=buy-me-a-coffee&logoColor=000000)](https://paypal.me/LezLez3800/1)

**🇫🇷 Français**  
Si ce projet vous est utile et que vous souhaitez soutenir mon travail, vous pouvez m'offrir un café via PayPal (1 € par défaut, ou le montant de votre choix) :
- Offrir un café (1 € par défaut) : [paypal.me/LezLez3800/1](https://paypal.me/LezLez3800/1)
- Montant libre : [paypal.me/LezLez3800](https://paypal.me/LezLez3800)

**🇬🇧 English**  
If you find this project useful and would like to support my work, you can buy me a coffee via PayPal (€1 by default, or any amount you choose):
- Buy me a coffee (€1 default): [paypal.me/LezLez3800/1](https://paypal.me/LezLez3800/1)
- Custom amount: [paypal.me/LezLez3800](https://paypal.me/LezLez3800)
