# RustNav

[Français](README.md) · **English**

Open source web browser written in Rust, with an interface inspired by Google Chrome. Created by **[Tanox9090](https://github.com/Tanox9090v2)**.

RustNav is **local only**: no account, no sync, no cloud, no telemetry.

![New tab](docs/newtab-en.png)
![Settings](docs/settings-en.png)

## Download

[Latest release](https://github.com/Tanox9090v2/RustNav/releases/latest) — Windows (installer or standalone executable) and Linux x86_64 (`.deb` or binary).

The Windows installer is signed with a self-signed certificate, so SmartScreen may warn you on first run ("More info" › "Run anyway").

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

Besides the sites you visit: your search engine (suggestions), the Chrome Web Store (extensions, uBlock Origin Lite), SmartScreen, GitHub (updates, can be disabled) and the AI provider you configure.

## Build

```sh
cargo build --release
```

- Windows: WebView2 Runtime (included in up-to-date Windows 10/11).
- Linux: `libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev`, or `sh packaging/linux/build-in-docker.sh`.
- macOS: scripts in `packaging/macos`, untested.

## License

[MIT](LICENSE) © 2026 Tanox9090. Independent project, not affiliated with Google; Chrome is a trademark of Google LLC.
