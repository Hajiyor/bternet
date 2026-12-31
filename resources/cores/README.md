# Core binaries

BterNet discovers its cores in this directory. On Windows, WireGuard, OpenVPN,
and OpenSSH can also use a system installation. The official Ookla CLI is
discovered separately and is subject to Ookla's terms.

## Installing and updating from Methods

The Methods tab displays the detected version and offers Verify, Install, and
Update where a package source is configured. Xray, sing-box, MasterDnsVPN,
VayDNS, and Slipstream use Windows x64 assets from the selected upstream release
repositories. DNSTT uses the community Windows build on dnstt.network and its
published checksum. The package must match the published SHA-256 before BterNet
extracts the selected files. Installed cores are stored alongside the user's
BterNet data. New connections select the managed version.

WireGuard and OpenVPN use the Microsoft WinGet packages. OpenSSH Client is a
Windows capability and its update button opens Windows Update. Verification
checks the installed Windows executable's publisher signature.

MHRV need the corresponding provider binaries.

## Expected layout

```
resources/cores/
├─ xray/
│  ├─ xray.exe
│  ├─ geoip.dat
│  └─ geosite.dat
├─ singbox/
│  └─ sing-box.exe
├─ wireguard/
│  ├─ wireguard.exe          (official Windows service CLI)
│  └─ wintun.dll
├─ openvpn/
│  └─ openvpn.exe
├─ dnstt/
│  └─ dnstt-client.exe
├─ masterdns/
│  └─ masterdns.exe + client_resolvers.txt (MasterDnsVPN client)
├─ vaydns/
│  └─ vaydns.exe             (upstream vaydns-client)
├─ slipstream/
│  └─ slipstream.exe         (upstream slipstream-client)
└─ mhrv/
   └─ mhrv.exe               ← proprietary, not yet supplied
```

SSH does not need a bundled binary — Windows 10+ ships `ssh.exe` in
`%SystemRoot%\System32\OpenSSH\`, and the SSH adapter looks there first.

The `.exe` / `.dll` / `.dat` files are gitignored. Drop them in before running
`npm run tauri build`.

## Licensing

Bundling third-party cores means shipping their licenses:

| Core | License | Note |
|---|---|---|
| Xray-core | MPL-2.0 | include `LICENSE` next to the binary |
| sing-box | GPL-3.0 | GPL — read the linking/distribution terms carefully |
| WireGuard (wireguard-go, wintun) | MIT / Prebuilt Binary License | Wintun redistribution has its own terms |
| OpenVPN | GPL-2.0 | |
| dnstt | MIT | |
| Ookla Speedtest CLI | **proprietary** | redistribution requires an agreement with Ookla — this is why the Cloudflare engine exists as the default |

Put each core's license file next to its binary; the installer picks up
everything under `resources/cores/`.
