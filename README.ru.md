<div align="center">

<img src="assets/banner.jpg" alt="Баннер BterNet" width="100%" />

# BterNet

**Многоядерный цепочечный VPN-клиент на Rust** *(Windows доступен сейчас • macOS и Android в планах)*

[![Версия](https://img.shields.io/badge/release-v0.0.0--beta-84CC16?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Hajiyor/bternet-client/releases/tag/v0.0.0-beta)
[![Платформа](https://img.shields.io/badge/Windows-x64-0F172A?style=for-the-badge&logo=windows&logoColor=84CC16)](https://github.com/Hajiyor/bternet-client/releases)
[![Rust](https://img.shields.io/badge/Rust-Core_%26_UI-1F2937?style=for-the-badge&logo=rust&logoColor=DEA584)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/Iced_0.13-wgpu_%2F_DX12-16A34A?style=for-the-badge)](https://iced.rs/)
[![Лицензия](https://img.shields.io/badge/License-GPL--3.0-22C55E?style=for-the-badge)](LICENSE)

<p>
  <a href="README.md">🇬🇧 English</a>
  &nbsp;•&nbsp;
  <a href="README.fa.md">🇮🇷 فارسی</a>
  &nbsp;•&nbsp;
  <a href="README.ru.md"><strong>🇷🇺 Русский</strong></a>
</p>

</div>

---

> [!WARNING]
> **Ранняя бета-версия (`v0.0.0-beta`)** — первый бета-релиз BterNet для Windows для раннего тестирования и обратной связи.

## ✨ Почему BterNet?

Большинство десктопных VPN-клиентов либо работают внутри тяжёлых оболочек Electron/WebView, либо привязывают вас к одному ядру. **BterNet** написан с нуля на **100% чистом Rust** с использованием **Iced 0.13 (DirectX 12 / wgpu)** — для мгновенного отклика и минимального потребления памяти, а внутри работает **компонуемый многоядерный движок**, созданный для устойчивого обхода жёсткой сетевой цензуры.

### Ключевые преимущества

| Категория | Возможности BterNet |
| :--- | :--- |
| ⚡ **Лёгкий клиент на Rust** | Без Electron и WebView2 — аппаратное ускорение `wgpu`/DX12, плавные анимации и минимальное потребление ОЗУ |
| 🔗 **Цепочечный многоядерный движок** | Объединяйте пред-туннели (Pre-Stage), прокси-ядра и модификаторы протоколов в единый управляемый конвейер |
| 🎨 **9 тем и настраиваемые акценты** | `BterNet`, `Тёмная`, `Карбон`, `Светлая`, `Латте`, `Полночь`, `Норд`, `Слива`, `Песок` — комфорт для глаз |
| 🌍 **4 языка интерфейса + BiDi** | Полная поддержка **персидского (RTL)**, **английского**, **русского** и **китайского** языков со шрифтом Vazirmatn |
| 🛡️ **Глубокая интеграция с Windows** | Системный прокси, TUN-режим (`wintun`), управление DNS по адаптерам (с UAC-помощником), раздача по LAN, автозапуск и безопасное восстановление после сбоев |
| 🧰 **Встроенный набор инструментов** | Менеджер подписок, параллельный массовый тест задержек, встроенный спидтест, проверка публичного IP и DNS, живые логи |
| 🪟 **Быстрая панель в системном трее** | Всплывающее окно в трее для мгновенного подключения/отключения, смены сервера и режима прокси без открытия главного окна |

---

## 🧩 Многоядерная архитектура и цепочки

<div align="center">
  <img src="assets/preview.jpg" alt="Обзор многоядерной архитектуры BterNet" width="92%" />
</div>

<br/>

В BterNet подключение представляет собой **управляемую цепочку (Supervised Chain)** из движков и модификаторов:

```mermaid
flowchart LR
    A["Пред-туннель (Pre-Stage)<br/>(DNSTT / MasterDNS / VayDNS / Slipstream / MHRV / SSH)"] -->|Локальный SOCKS| B["Терминальное прокси-ядро<br/>(Xray / sing-box / Zurvan)"]
    B -->|"+ Модификаторы<br/>(TLS Fragment / SNI Spoof)"| C["Сеть Windows<br/>(System Proxy / TUN / LAN)"]
    D["Полный туннель (Full Tunnel)<br/>(WireGuard / OpenVPN)"] --> C
```

### Поддерживаемые ядра и протоколы

| Роль | Ядро / Движок | Протоколы и возможности |
| :--- | :--- | :--- |
| **Терминальные прокси-ядра** | **Xray-core** | `VLESS` (Reality / XTLS / Vision / WS / gRPC / xhttp), `VMess`, `Trojan`, `Shadowsocks`, `SOCKS` / `HTTP`, пользовательский JSON |
| | **sing-box** | `Hysteria2`, `Hysteria`, `TUIC`, `ShadowTLS`, `AnyTLS`, TUN-режим (`wintun.dll`) |
| | **Zurvan Core** | Сверхбыстрое прокси-ядро на Rust (`zurvan.exe`) |
| **Полные туннели** | **WireGuard** | Нативная служба WireGuard для Windows + `wintun.dll` |
| | **OpenVPN** | Полная интеграция профилей `.ovpn` |
| **Пред-туннели (Pre-Stage)** | **DNSTT** | DNS-туннель (автономно или в связке **`DNSTT + SSH`**) |
| | **SSH** | Использует встроенный OpenSSH Windows (`ssh.exe`) |
| | **MasterDNS** | Клиент DNS-туннеля MasterDnsVPN |
| | **VayDNS** | Клиент `vaydns-client` |
| | **Slipstream** | Клиент `slipstream-client` |
| | **MHRV** | Адаптер провайдерского туннеля |
| **Модификаторы** | **TLS Fragment** | Фрагментация пакетов TLS ClientHello для обхода DPI |
| | **SNI Spoof** | Подмена Server Name Indication на поддерживаемых ядрах |

---

## 🛠️ Встроенные инструменты

- **Умный парсер ссылок и буфера обмена** — вставляйте одиночные ссылки (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `tuic://` и др.), списки, Base64-подписки или сырой JSON.
- **Менеджер подписок** — добавление, обновление и точный разбор подписок с сохранением всех параметров Reality (`pbk`, `sid`, `fp`, `spx`) и транспорта.
- **Параллельный пакетный тест задержек** — одновременная проверка десятков конфигураций в одном управляемом процессе с сортировкой по реальному отклику.
- **Менеджер DNS и проверка DNS** — применение готовых пресетов или собственных профилей DNS на нужный сетевой адаптер через встроенный UAC-помощник.
- **Встроенный Speedtest** — измерение загрузки, отдачи, пинга и джиттера прямо в клиенте (Cloudflare по умолчанию + опциональное обнаружение Ookla CLI).
- **Менеджер ядер внутри приложения** — проверка версий, сверка контрольных сумм SHA-256, установка и обновление поддерживаемых ядер.
- **Раздача по LAN и режимы прокси** — быстрое переключение между **System Proxy**, **TUN** и **локальным прокси** с возможностью раздачи подключения в локальную сеть.

---

## 📦 Скачивание и установка

Выберите удобный формат на странице [**GitHub Releases**](https://github.com/Hajiyor/bternet-client/releases):

- **Установщик (Рекомендуется):** скачайте **`BterNet-0.0.0-beta-Windows-x64-Setup.exe`** и запустите для полноценной установки с ярлыками и деинсталлятором.
- **Портативная версия (ZIP):** скачайте **`BterNet-0.0.0-beta-Windows-x64-Portable.zip`**, распакуйте в любую папку и запустите **`BterNet.exe`** без установки.

*(Опционально)* Проверьте целостность файлов с помощью соответствующих `.sha256` контрольных сумм.

---

## 🏗️ Сборка из исходников (Windows x64)

### Требования
- Инструментарий **Rust** (`x86_64-pc-windows-msvc`)
- **Visual Studio Build Tools** (MSVC) и **Windows 10/11 SDK** (`rc.exe`)

### Компиляция

```powershell
git clone https://github.com/Hajiyor/bternet-client.git
cd bternet-client
cargo build --release
```

Готовый исполняемый файл будет создан по пути `target\release\betrnet-native.exe`.

### Бинарные файлы ядер
Сторонние ядра (`xray.exe`, `sing-box.exe`, `zurvan.exe`, `wintun.dll`, `geoip.dat`, `geosite.dat`) не хранятся в Git и поставляются в составе **GitHub Releases**. Подробная структура каталогов описана в [`resources/cores/README.md`](resources/cores/README.md).

---

## 📜 Лицензия и авторство

- **Исходный код BterNet:** распространяется под лицензией [**GNU General Public License v3.0 or later (GPL-3.0-or-later)**](LICENSE).
  - ✅ Свободное использование, изучение, модификация и участие в разработке.
  - 🚫 **Запрет на закрытое присвоение и ребрендинг:** любые распространяемые или модифицированные версии **обязаны** оставаться открытыми под GPL-3.0 с сохранением указания авторства **Hajiyor / BterNet**. Использование имени и фирменного стиля BterNet для неофициальных форков без разрешения запрещено.
- **Сторонние ядра и шрифты:** см. [`THIRD_PARTY_LICENSES.txt`](THIRD_PARTY_LICENSES.txt).
