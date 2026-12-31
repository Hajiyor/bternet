<div align="center">

<img src="assets/banner.jpg" alt="بنر BterNet" width="100%" />

# BterNet

**کلاینت VPN چندهسته‌ای و زنجیره‌ای — ساخته‌شده با Rust** *(نسخه‌ی ویندوز آماده • مک و اندروید در نقشه راه)*

[![نسخه](https://img.shields.io/badge/release-v0.0.0--beta-84CC16?style=for-the-badge&logo=github&logoColor=white)](https://github.com/Hajiyor/bternet-client/releases/tag/v0.0.0-beta)
[![پلتفرم](https://img.shields.io/badge/Windows-x64-0F172A?style=for-the-badge&logo=windows&logoColor=84CC16)](https://github.com/Hajiyor/bternet-client/releases)
[![Rust](https://img.shields.io/badge/Rust-Core_%26_UI-1F2937?style=for-the-badge&logo=rust&logoColor=DEA584)](https://www.rust-lang.org/)
[![رابط کاربری](https://img.shields.io/badge/Iced_0.13-wgpu_%2F_DX12-16A34A?style=for-the-badge)](https://iced.rs/)
[![لایسنس](https://img.shields.io/badge/License-GPL--3.0-22C55E?style=for-the-badge)](LICENSE)

<p>
  <a href="README.md">🇬🇧 English</a>
  &nbsp;•&nbsp;
  <a href="README.fa.md"><strong>🇮🇷 فارسی</strong></a>
  &nbsp;•&nbsp;
  <a href="README.ru.md">🇷🇺 Русский</a>
</p>

</div>

---

> [!WARNING]
> **نسخه‌ی بتای اولیه (`v0.0.0-beta`)** — اولین نسخه‌ی بتای BterNet برای ویندوز جهت تست اولیه و دریافت بازخورد.

## ✨ چرا BterNet؟

بیشتر کلاینت‌های دسکتاپ یا روی پوسته‌های سنگین Electron/WebView ساخته شده‌اند یا کاربر را به یک هسته‌ی واحد محدود می‌کنند. **BterNet** از پایه با **۱۰۰٪ زبان Rust** و فریم‌ورک **Iced 0.13 (DirectX 12 / wgpu)** ساخته شده تا رابطی فوق‌العاده سبک، روان و بدون لگ ارائه دهد — و در پس‌زمینه از یک **موتور چندهسته‌ای و ترکیب‌پذیر (Chainable)** برای عبور از شدیدترین محدودیت‌های شبکه استفاده می‌کند.

### نگاهی سریع به ویژگی‌ها

| بخش | امکانات BterNet |
| :--- | :--- |
| ⚡ **معماری سبک با Rust** | بدون Electron و WebView2 — رندر سخت‌افزاری با `wgpu`/DX12، انیمیشن‌های روان و مصرف حافظه‌ی بسیار پایین |
| 🔗 **موتور چندهسته‌ای و زنجیره‌ای** | امکان ترکیب تانل‌های پیش‌مرحله (Pre-Stage)، هسته‌های پروکسی نهایی و ماژول‌های دورزدن DPI در یک زنجیره‌ی یکپارچه |
| 🎨 **۹ تم اختصاصی + رنگ‌های تأکید** | تم‌های `بترنت`، `تیره`، `کربنی`، `روشن`، `لاته`، `نیمه‌شب`، `نورد`، `آلویی` و `شنی` با طراحی کم‌فشار برای چشم |
| 🌍 **۴ زبان + راست‌به‌چپ واقعی** | پشتیبانی کامل از **فارسی (RTL دقیق)**، **انگلیسی**، **روسی** و **چینی** با فونت Vazirmatn و ایزوله‌سازی صحیح BiDi |
| 🛡️ **یکپارچگی عمیق با ویندوز** | پروکسی سیستم، حالت TUN (`wintun`)، مدیریت DNS هر کارت شبکه، اشتراک‌گذاری LAN، اجرای خودکار و بازیابی امن بعد از کرش |
| 🧰 **ابزارهای شبکه‌ی داخلی** | مدیریت ساب‌اسکریپشن، تست پینگ گروهی و موازی، اسپیدتست داخلی، بررسی IP عمومی و DNS و نمایشگر زنده‌ی لاگ‌ها |
| 🪟 **پنجره‌ی سریع سینی سیستم (Tray)** | پنجره‌ی شناور سریع در کنار ساعت ویندوز برای اتصال/قطع، تغییر سرور و تغییر حالت پروکسی بدون باز کردن پنجره‌ی اصلی |

---

## 🧩 معماری چندهسته‌ای و زنجیره‌ای

<div align="center">
  <img src="assets/preview.jpg" alt="نمای کلی معماری چندهسته‌ای BterNet" width="92%" />
</div>

<br/>

در BterNet هر اتصال می‌تواند یک **زنجیره‌ی نظارت‌شده (Supervised Chain)** از چند موتور و اصلاح‌کننده باشد:

```mermaid
flowchart LR
    A["تانل پیش‌مرحله (Pre-Stage)<br/>(DNSTT / MasterDNS / VayDNS / Slipstream / MHRV / SSH)"] -->|SOCKS محلی| B["هسته‌ی پروکسی نهایی<br/>(Xray / sing-box / Zurvan)"]
    B -->|"+ اصلاح‌کننده‌ها<br/>(TLS Fragment / SNI Spoof)"| C["شبکه‌ی ویندوز<br/>(System Proxy / TUN / LAN)"]
    D["تانل کامل (Full Tunnel)<br/>(WireGuard / OpenVPN)"] --> C
```

### هسته‌ها و پروتکل‌های پشتیبانی‌شده

| نقش در زنجیره | هسته / موتور | پروتکل‌ها و قابلیت‌ها |
| :--- | :--- | :--- |
| **هسته‌های پروکسی نهایی** | **Xray-core** | `VLESS` (Reality / XTLS / Vision / WS / gRPC / xhttp)، `VMess`، `Trojan`، `Shadowsocks`، `SOCKS` / `HTTP` و JSON سفارشی |
| | **sing-box** | `Hysteria2`، `Hysteria`، `TUIC`، `ShadowTLS`، `AnyTLS` و حالت TUN با `wintun.dll` |
| | **Zurvan Core** | هسته‌ی پروکسی فوق‌سریع مبتنی بر Rust (`zurvan.exe`) |
| **تانل‌های کامل** | **WireGuard** | سرویس رسمی WireGuard ویندوز + `wintun.dll` |
| | **OpenVPN** | پشتیبانی کامل از پروفایل‌های `.ovpn` |
| **تانل‌های پیش‌مرحله** | **DNSTT** | تانل DNS (تکی یا ترکیبی به صورت **`DNSTT + SSH`**) |
| | **SSH** | استفاده از OpenSSH داخلی ویندوز (`ssh.exe`) |
| | **MasterDNS** | کلاینت تانل DNS از پروژه‌ی MasterDnsVPN |
| | **VayDNS** | کلاینت تانل `vaydns-client` |
| | **Slipstream** | کلاینت تانل `slipstream-client` |
| | **MHRV** | آداپتور تانل اختصاصی (در صورت وجود باینری) |
| **اصلاح‌کننده‌ها (Modifiers)** | **TLS Fragment** | قطعه‌قطعه‌کردن بسته‌های TLS ClientHello برای عبور از فیلترینگ DPI |
| | **SNI Spoof** | تغییر و جعل نام دامنه‌ی SNI روی هسته‌های پشتیبانی‌شده |

---

## 🛠️ ابزارها و امکانات داخلی

- **پارسر هوشمند کلیپ‌بورد و لینک‌ها** — لینک‌های تکی (`vless://`, `vmess://`, `trojan://`, `ss://`, `hy2://`, `tuic://` و غیره)، لیست‌های چندتایی، ساب‌اسکریپشن‌های Base64 یا JSON خام را مستقیم در برنامه پیست کنید.
- **مدیریت ساب‌اسکریپشن** — افزودن، به‌روزرسانی و پارس دقیق لینک‌های ساب با حفظ کامل پارامترهای Reality (`pbk`, `sid`, `fp`, `spx`) و تنظیمات ترنسپورت.
- **تست تأخیر گروهی و موازی (Batch Test)** — تست هم‌زمان ده‌ها سرور در یک پروسه‌ی نظارت‌شده و مرتب‌سازی بر اساس تأخیر واقعی اتصال.
- **مدیریت DNS و پروب DNS** — اعمال DNSهای آماده یا پروفایل‌های شخصی روی کارت شبکه‌ی دلخواه با ابزار کمکی UAC ویندوز و بررسی دسترسی DNS.
- **اسپیدتست داخلی** — اندازه‌گیری سرعت دانلود، آپلود، پینگ و جیتر داخل خود برنامه (موتور پیش‌فرض Cloudflare + پشتیبانی از Ookla CLI).
- **مدیریت و به‌روزرسانی هسته‌ها** — بررسی نسخه‌ی هسته‌ها، اعتبارسنجی امضای SHA-256 و نصب یا آپدیت هسته‌ها از داخل بخش تنظیمات/روش‌ها.
- **اشتراک‌گذاری LAN و حالت‌های پروکسی** — جابه‌جایی سریع بین **پروکسی سیستم**، **حالت TUN** و **پروکسی محلی** همراه با امکان اشتراک‌گذاری روی شبکه‌ی محلی (LAN).

---

## 📦 دانلود و نصب

بسته به نیازتان یکی از دو حالت را از [**GitHub Releases**](https://github.com/Hajiyor/bternet-client/releases) دانلود کنید:

- **نسخه‌ی نصب‌کننده (پیشنهادی):** فایل **`BterNet-0.0.0-beta-Windows-x64-Setup.exe`** را دانلود و اجرا کنید تا برنامه همراه با میانبر منوی استارت، دسکتاپ و Uninstaller کامل نصب شود.
- **نسخه‌ی پرتابل (ZIP فشرده):** فایل **`BterNet-0.0.0-beta-Windows-x64-Portable.zip`** را اکسترکت کرده و بدون نیاز به نصب، مستقیم **`BterNet.exe`** را اجرا کنید.

*(اختیاری)* می‌توانید سلامت فایل‌ها را با فایل `.sha256` کنار هر نسخه بررسی کنید.

---

## 🏗️ کامپایل از سورس (ویندوز ۶۴ بیتی)

### پیش‌نیازها
- ابزارهای **Rust** (تارگت `x86_64-pc-windows-msvc`)
- **Visual Studio Build Tools** (MSVC) و **Windows 10/11 SDK** (`rc.exe`)

### دستورات ساخت

```powershell
git clone https://github.com/Hajiyor/bternet-client.git
cd bternet-client
cargo build --release
```

فایل اجرایی نهایی در مسیر `target\release\betrnet-native.exe` ساخته می‌شود.

### باینری هسته‌ها
فایل‌های اجرایی هسته‌های جانبی (`xray.exe`, `sing-box.exe`, `zurvan.exe`, `wintun.dll`, `geoip.dat`, `geosite.dat`) داخل Git قرار نمی‌گیرند و همراه بسته‌های **GitHub Releases** ارائه می‌شوند. ساختار پوشه‌ها در [`resources/cores/README.md`](resources/cores/README.md) توضیح داده شده است.

---

## 📜 لایسنس و مالکیت معنوی

- **سورس‌کد BterNet:** تحت مجوز [**GNU General Public License v3.0 or later (GPL-3.0-or-later)**](LICENSE) منتشر شده است.
  - ✅ استفاده، بررسی، ویرایش و مشارکت برای همه آزاد است.
  - 🚫 **ممنوعیت سرقت کد، بسته‌متن‌کردن و تغییر برند:** هرگونه بازنشر یا نسخه‌ی تغییریافته **باید** همچنان متن‌باز تحت GPL-3.0 بماند و نام و حقوق سازنده‌ی اصلی (**Hajiyor / BterNet**) را به وضوح حفظ کند. استفاده از نام، لوگو و هویت بصری BterNet برای فورک‌های غیررسمی بدون اجازه ممنوع است.
- **هسته‌ها و فونت‌های شخص ثالث:** جزئیات لایسنس هسته‌ها در فایل [`THIRD_PARTY_LICENSES.txt`](THIRD_PARTY_LICENSES.txt) درج شده است.
