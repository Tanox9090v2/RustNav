# RustNav

[Français](README.md) · **English**

Open source web browser written in Rust, with an interface inspired by Google Chrome. Created by **[Tanox9090](https://github.com/Tanox9090v2)**.

RustNav is **local only**: no account, no sync, no cloud, no telemetry.

![New tab](docs/newtab-en.png)
![Settings](docs/settings-en.png)

This repository ships the local edition. An edition with optional account and sync is available at [rustnav.tanox.fr](https://rustnav.tanox.fr).

## Download — version 0.9.0

| System | Files |
|---|---|
| Windows — all architectures | [installer](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-Setup-0.9.0-windows-universal.exe) |
| Windows x64 | [installer](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-Setup-0.9.0-windows-x64.exe) · [portable](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-windows-x64-portable.zip) |
| Windows x86 (32 bits) | [installer](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-Setup-0.9.0-windows-x86.exe) · [portable](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-windows-x86-portable.zip) |
| Windows ARM64 | [installer](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-Setup-0.9.0-windows-arm64.exe) · [portable](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-windows-arm64-portable.zip) |
| macOS Apple Silicon + Intel | [.zip](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-macos-universal.zip) |
| macOS Apple Silicon | [.zip](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-macos-arm64.zip) |
| macOS Intel | [.zip](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-macos-x64.zip) |
| Linux x64 | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/rustnav_0.9.0_amd64.deb) · [binary](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-linux-x64) |
| Linux x86 (32 bits) | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/rustnav_0.9.0_i386.deb) · [binary](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-linux-x86) |
| Linux ARM64, Raspberry Pi OS 64-bit | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/rustnav_0.9.0_arm64.deb) · [binary](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-linux-arm64) |
| Linux ARMv7, Raspberry Pi OS 32-bit | [.deb](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/rustnav_0.9.0_armhf.deb) · [binary](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-linux-armv7) |
| Android 7+ | [.apk](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-android.apk) |
| iPhone / iPad (iOS 15+) | [.ipa](https://github.com/Tanox9090v2/RustNav/releases/download/v0.9.0/RustNav-0.9.0-ios-unsigned.ipa) |

All versions: [Releases](https://github.com/Tanox9090v2/RustNav/releases).

- **Windows**: the installer is signed with a self-signed certificate, SmartScreen may warn ("More info" › "Run anyway").
- **Portable**: unzip and run `rustnav.exe`; data stays in `RustNavData`, next to it. Encrypted passwords and history are tied to the Windows account: they do not open on another PC.
- **macOS**: the app is not notarized, right-click › Open on first launch.
- **iPhone / iPad**: the IPA is unsigned; install it with [AltStore](https://altstore.io) or Sideloadly.
- **Android and iOS** are a simplified mobile edition (tabs, bookmarks, history, search engines): no extensions, AI assistant or password manager.
- The macOS, iOS, ARM and 32-bit builds are compiled automatically and have not been tested on real devices.

## Features

- Tabs, private tabs, permanent groups, tab freezing to free RAM, session restore
- Bookmarks, history, downloads, custom search engines
- Import from Chrome, Edge, Brave, Vivaldi, Opera, Firefox, Floorp, Zen, LibreWolf, Waterfox; bookmark HTML files and password CSV files
- Passwords, history and sessions encrypted (AES-256, key protected by Windows); Windows PIN required to show or export a password
- Passkeys through Windows Hello, Microsoft Defender SmartScreen protection
- Chrome Web Store extensions (Windows) and ad blocking (uBlock Origin Lite)
- Optional AI assistant with your own key or a local model (Ollama, LM Studio), can be disabled
- 9 themes, custom colors, Liquid Glass
- Interface in French, English, Spanish and German (Settings › Appearance)

## Services contacted

Besides the sites you visit: your search engine (suggestions), the Chrome Web Store (extensions, uBlock Origin Lite), Google Translate (only when you ask for a translation), SmartScreen, GitHub (updates, can be disabled) and the AI provider you configure.

## Build

```sh
cargo build --release
```

- Windows: WebView2 Runtime (included in up-to-date Windows 10/11).
- Linux: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev`, or `sh packaging/linux/build-in-docker.sh`.
- macOS: `cargo build --release`, then `sh packaging/macos/make-app.sh`.
- Android: `sh mobile/android/build.sh` (JDK 17+ and Android SDK). iOS: `sh mobile/ios/build.sh` (macOS and Xcode).
- All platforms: the [`build.yml`](.github/workflows/build.yml) workflow.

## License

[MIT](LICENSE) © 2026 Tanox9090. Independent project, not affiliated with Google; Chrome is a trademark of Google LLC.
