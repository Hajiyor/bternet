# BterNet for Windows (`v0.0.0-beta`)

> **Early Beta Notice / نسخه‌ی بتای اولیه**
> This is the initial `v0.0.0-beta` release of **BterNet Native** for Windows — shipped as-is with all its strengths and rough edges for early testing and feedback.

A 100% pure Rust native Windows multi-core VPN / anti-censorship client built with [Iced 0.13](https://iced.rs/) (GPU-accelerated `wgpu`/DX12) and full Persian RTL + English support.

## Highlights

- **Pure Rust Native UI** — Lightweight single-binary desktop client with hardware-accelerated rendering, custom themes, Vazirmatn typography, and Windows system tray popup.
- **Multi-Core & Chainable Engine** — Supports **Xray-core**, **sing-box**, **Zurvan**, **WireGuard**, **OpenVPN**, **SSH**, and DNS tunnel pre-stages (**DNSTT**, **MasterDNS**, **VayDNS**, **Slipstream**, **MHRV**), plus **TLS Fragment** and **SNI Spoof** modifiers.
- **System Integration** — Windows System Proxy & TUN mode, DNS management, LAN sharing, autostart, and crash-safe proxy restoration.
- **Built-in Tools** — Subscription management, batch latency testing, public IP & DNS probe, and built-in speedtest.

## Building from Source (Windows x64)

Prerequisites:
- Rust toolchain (MSVC target)
- Windows SDK (`rc.exe` for embedding icon & manifest)

```powershell
cargo build --release
```

The compiled executable will be at `target\release\betrnet-native.exe`.

### Runtime Core Binaries

Third-party core executables (`xray.exe`, `sing-box.exe`, `zurvan.exe`, `wintun.dll`, `geoip.dat`, `geosite.dat`) are not committed to Git. See [`resources/cores/README.md`](resources/cores/README.md) for the expected directory layout, or download a pre-packaged build from **GitHub Releases**.

## License

- BterNet source code: [MIT License](LICENSE)
- Bundled third-party cores & fonts: see [THIRD_PARTY_LICENSES.txt](THIRD_PARTY_LICENSES.txt)
