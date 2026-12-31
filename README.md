<div align="center">

<img src="assets/banner.jpg" alt="BterNet Banner" width="100%" />

# BterNet

**Multi-core, chainable VPN client — built in Rust.** *(Windows available now • macOS & Android planned)*

[![Version](https://img.shields.io/badge/release-v0.0.0--beta-84CC16?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Hajiyor/bternet-client/releases/tag/v0.0.0-beta)
[![Platform](https://img.shields.io/badge/Windows-x64-0F172A?style=for-the-badge&logo=windows&logoColor=84CC16)](https://github.com/Hajiyor/bternet-client/releases)
[![Rust](https://img.shields.io/badge/Rust-Core_%26_UI-1F2937?style=for-the-badge&logo=rust&logoColor=DEA584)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/Iced_0.13-wgpu_%2F_DX12-16A34A?style=for-the-badge)](https://iced.rs/)
[![License](https://img.shields.io/badge/License-GPL--3.0-22C55E?style=for-the-badge)](LICENSE)

<p>
  <a href="README.md"><strong>🇬🇧 English</strong></a>
  &nbsp;•&nbsp;
  <a href="README.fa.md">🇮🇷 فارسی</a>
  &nbsp;•&nbsp;
  <a href="README.ru.md">🇷🇺 Русский</a>
</p>

</div>

---

> [!WARNING]
> **Early Beta (`v0.0.0-beta`)** — First public beta of BterNet for Windows, released openly for early testing and feedback. Expect rapid iteration.

## ✨ Why BterNet?

Most desktop VPN clients either wrap heavy Electron/WebView shells or lock you into a single proxy core. **BterNet** is engineered from the ground up in **100% pure Rust** using **Iced 0.13 (DirectX 12 / wgpu)** for an ultra-lightweight, zero-lag native experience — backed by a **composable, multi-core chaining engine** built specifically for resilient connectivity under harsh network censorship.

### Highlights at a Glance

| Area | What BterNet Delivers |
| :--- | :--- |
| ⚡ **Lightweight Rust Engine & UI** | Zero Electron, zero WebView2 overhead — hardware-accelerated `wgpu`/DX12 rendering, crisp animations, and low memory footprint |
| 🔗 **Chainable Multi-Core Engine** | Combine pre-stage tunnels, terminal proxy cores, and protocol modifiers in a single supervised connection pipeline |
| 🎨 **9 Themes & Custom Accents** | `BterNet`, `Dark`, `Carbon`, `Light`, `Latte`, `Midnight`, `Nord`, `Plum`, `Sand` — designed for low eye strain |
| 🌍 **4 UI Languages + True BiDi** | Full **Persian (RTL)**, **English**, **Russian**, and **Chinese** support with Vazirmatn typography & proper BiDi isolation |
| 🛡️ **Deep Windows Integration** | System Proxy, TUN (Wintun), per-adapter DNS control (with elevated helper), LAN sharing, autostart, and crash-safe restoration |
| 🧰 **Built-in Network Toolkit** | Subscription manager, 32-way parallel batch latency tester, Cloudflare/Ookla speedtest, public IP & DNS probe, and live log stream |
| 🪟 **Smart System Tray Popup** | Fast-access floating tray panel for quick connect/disconnect, server switching, and mode toggles without opening the main window |

---

## 🧩 Multi-Core & Chainable Architecture

<div align="center">
  <img src="assets/preview.jpg" alt="BterNet Multi-Core Overview" width="92%" />
</div>

<br/>

In BterNet, a connection isn't limited to one static binary — it is a **supervised chain** of engines and modifiers:

```mermaid
flowchart LR
    A["Pre-Stage Tunnel<br/>(DNSTT / MasterDNS / VayDNS / Slipstream / MHRV / SSH)"] -->|Local SOCKS| B["Terminal Proxy Core<br/>(Xray / sing-box / Zurvan)"]
    B -->|"+ Modifiers<br/>(TLS Fragment / SNI Spoof)"| C["Windows Network<br/>(System Proxy / TUN / LAN)"]
    D["Full Tunnel<br/>(WireGuard / OpenVPN)"] --> C
```

### Supported Engines & Protocols

| Role | Engine / Core | Protocols & Capabilities |
| :--- | :--- | :--- |
| **Terminal Proxy Cores** | **Xray-core** | `VLESS` (Reality / XTLS / Vision / WS / gRPC / xhttp), `VMess`, `Trojan`, `Shadowsocks`, `SOCKS` / `HTTP`, Custom JSON |
| | **sing-box** | `Hysteria2`, `Hysteria`, `TUIC`, `ShadowTLS`, `AnyTLS`, TUN (`wintun.dll`) |
| | **Zurvan Core** | Ultra-fast Rust proxy core (`zurvan.exe`) |
| **Full Tunnels** | **WireGuard** | Native Windows WireGuard service + `wintun.dll` |
| | **OpenVPN** | Full `.ovpn` tunnel integration |
| **Pre-Stage Tunnels** | **DNSTT** | DNS tunnel (standalone or stacked as **`DNSTT + SSH`**) |
| | **SSH** | Uses built-in Windows OpenSSH (`ssh.exe`) |
| | **MasterDNS** | MasterDnsVPN DNS tunnel client |
| | **VayDNS** | Upstream `vaydns-client` tunnel |
| | **Slipstream** | Upstream `slipstream-client` tunnel |
| | **MHRV** | Provider-supplied tunnel adapter |
| **Spec Modifiers** | **TLS Fragment** | Splits TLS ClientHello packets to bypass DPI inspection |
| | **SNI Spoof** | Rewrites Server Name Indication on supported cores |

---

## 🛠️ Built-in Tools & Capabilities

- **Smart Clipboard & Link Parser** — Paste single links (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `tuic://`, etc.), bulk lists, Base64 subscriptions, or raw JSON directly into the app.
- **Subscription Manager** — Add, refresh, organize, and auto-parse subscription URLs with full preservation of Reality (`pbk`, `sid`, `fp`, `spx`) and transport parameters.
- **Parallel Batch Latency Tester** — Tests dozens of configs simultaneously in a single supervised core instance and ranks servers by real end-to-end latency.
- **DNS Manager & DNS Probe** — Apply custom DNS presets (or saved custom profiles) per network adapter with automatic Windows UAC helper, plus built-in DNS reachability probing.
- **Built-in Speedtest** — Measure download, upload, ping, and jitter directly inside the app (Cloudflare default, plus optional Ookla CLI detection).
- **In-App Core Package Manager** — Verify SHA-256 checksums, check installed versions, and install or update supported core binaries from the Methods/Settings screen.
- **LAN Sharing & Proxy Modes** — Switch cleanly between **System Proxy**, **TUN Mode**, and **Manual / Local Proxy**, with optional LAN sharing for other devices on your network.

---

## 📦 Download & Quick Start

Choose your preferred format from [**GitHub Releases**](https://github.com/Hajiyor/bternet-client/releases):

- **Installer (Recommended):** Download **`BterNet-0.0.0-beta-Windows-x64-Setup.exe`** and run it to install BterNet with Start Menu & Desktop shortcuts and a clean uninstaller.
- **Portable (ZIP):** Download **`BterNet-0.0.0-beta-Windows-x64-Portable.zip`**, extract anywhere, and run **`BterNet.exe`** — no installation required.

*(Optional)* Verify file integrity using the matching `.sha256` checksum attached to the release.

---

## 🏗️ Building from Source (Windows x64)

### Prerequisites
- **Rust** toolchain (`x86_64-pc-windows-msvc`)
- **Visual Studio Build Tools** (MSVC C++ linker) & **Windows 10/11 SDK** (`rc.exe`)

### Compile

```powershell
git clone https://github.com/Hajiyor/bternet-client.git
cd bternet-client
cargo build --release
```

The compiled executable is produced at `target\release\betrnet-native.exe`.

### Bundled Core Binaries
Third-party core binaries (`xray.exe`, `sing-box.exe`, `zurvan.exe`, `wintun.dll`, `geoip.dat`, `geosite.dat`) are intentionally excluded from Git and distributed in **GitHub Releases**. See [`resources/cores/README.md`](resources/cores/README.md) for the exact folder layout.

---

## 📜 License & Attribution

- **BterNet Source Code:** Licensed under [**GNU General Public License v3.0 or later (GPL-3.0-or-later)**](LICENSE).
  - ✅ Free to use, study, modify, and contribute to.
  - 🚫 **No closed-source theft or rebranding:** Any redistributed or modified version **must** remain open-source under GPL-3.0 with full original attribution to **Hajiyor / BterNet**. The BterNet name and branding may not be used for unofficial forks without permission.
- **Third-Party Cores & Fonts:** See [`THIRD_PARTY_LICENSES.txt`](THIRD_PARTY_LICENSES.txt) for upstream licenses (`Xray-core`, `sing-box`, `Zurvan`, `Wintun`, `Vazirmatn`, `JetBrains Mono`).
