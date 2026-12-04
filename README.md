<div align="center">

<img src="assets/logo/vantel-logo-verde-negro-1024.png" width="120" alt="Vantel logo">

# Vantel

**Top bar, dock, Start menu and live wallpapers for Windows 10 and 11.**<br>
Free, with the source code in plain sight.

<br>

<a href="https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe"><img src="https://img.shields.io/badge/%E2%AC%87%20Download%20Vantel%20for%20Windows-2EDE96?style=for-the-badge&labelColor=0A110F&color=2EDE96" alt="Download Vantel for Windows" height="44"></a>

<sub>Windows 10 and 11 &nbsp;·&nbsp; one installer, 8 languages</sub>

<br>

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-30363D?style=flat-square)
![Written in Rust](https://img.shields.io/badge/Rust-30363D?style=flat-square&logo=rust&logoColor=white)
![License: source available](https://img.shields.io/badge/License-Source%20available-30363D?style=flat-square)
[![Latest release](https://img.shields.io/github/v/release/vastadev/vantel?style=flat-square&color=2EDE96&labelColor=0A110F)](https://github.com/vastadev/vantel/releases/latest)

[Website](https://vantel.capataz.cl) &nbsp;·&nbsp; [Releases](https://github.com/vastadev/vantel/releases) &nbsp;·&nbsp; [Support the project](https://vantel.capataz.cl/#apoyar) &nbsp;·&nbsp; [Discord](https://discord.gg/8QFywycv9D) &nbsp;·&nbsp; [Leer en español](README.es.md)

</div>

---

## What you get

| | |
|---|---|
| **Top bar** | Clock and calendar, CPU, GPU, RAM, disks, network, Wi-Fi, battery, volume, Bluetooth, brightness, media, weather, tray and more. |
| **Dock** | Its own dock that replaces the Windows taskbar. |
| **Start menu and launcher** | Search and pinned apps. |
| **Live wallpapers** | 10 animated styles, a video, an image or a rotating folder. |
| **Themes** | Full themes, icons per widget and your own colors. |
| **Productivity** | Notes, tasks, alarms, pomodoro, a process viewer and Google Calendar. |
| **Clipboard** | History with images, files and pinned items. |
| **And also** | Virtual desktops, its own notifications and startup profiles. |

Everything is available to everyone.

## Your data stays with you

No accounts and no cloud: your data lives on your PC, and you can export your settings to a `.vantel` file to move them to another computer.

Vantel only connects to the internet to check for updates, for support when you ask for it, for the weather and, if you turn it on, for Google Calendar (directly between your PC and Google).

## Install

1. [Download the installer](https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe).
2. Run it and pick your language.

Updates are checked against an Ed25519 signature before they are installed.

### If Windows blocks the installation

- **"Windows protected your PC" (SmartScreen):** click **More info**, then **Run anyway**.
- **"Smart App Control" (Windows 11)** blocks the installer and has **no exception button**. The only way through is to turn it off: Windows Security > App & browser control > Smart App Control settings > Off. It is your decision. On recent Windows 11 updates you can turn it back on later; on older versions, turning it back on means reinstalling Windows.
- **Why it happens:** the installer does not have a paid publisher signature yet, so Windows does not know it. The code is public so you can review it, and you can check your download against the SHA256 of `Vantel-Setup.exe` 1.0.0 (PowerShell: `Get-FileHash .\Vantel-Setup.exe`):

```
bbc793c842cb12ed093b0d5597a4e9354176fd479d2069db51c599546849c976
```

## Support

One person maintains Vantel. If it is useful to you, you can [make a donation](https://vantel.capataz.cl/#apoyar). It pays for development time, the installer signature and the update server. Donating does not unlock anything: everything is already yours.

<p align="center">
<a href="https://ko-fi.com/vastadev"><img src="https://img.shields.io/badge/Ko--fi-Buy%20me%20a%20coffee-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white" alt="Ko-fi" height="40"></a>
&nbsp;
<a href="https://link.mercadopago.cl/vastadev"><img src="https://img.shields.io/badge/Mercado%20Pago-Chile%20and%20Latam-009EE3?style=for-the-badge&logo=mercadopago&logoColor=white" alt="Mercado Pago" height="40"></a>
<a href="https://discord.gg/8QFywycv9D"><img src="https://img.shields.io/badge/Discord-Join%20the%20community-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" height="40"></a>
</p>

☕ **[Ko-fi](https://ko-fi.com/vastadev)**: a coffee, no account needed.<br>
💙 **[Mercado Pago](https://link.mercadopago.cl/vastadev)**: for Chile and Latam.<br>
💬 **[Discord](https://discord.gg/8QFywycv9D)**: questions, ideas and help.

A star ⭐, a bug report or sharing it with a friend also helps a lot.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

**Vantel is not open source.** The code is published so you can read and audit it, under the [Vantel Source-Available License](LICENSE).

| | |
|---|---|
| ✅ | Use the official installers for free, at home or at work. |
| ✅ | Read and review the code; build it locally to verify it or to contribute. |
| ✅ | Send issues and pull requests. |
| ❌ | Modify it to create other versions, redistribute it or reuse it in other projects. |
| ❌ | Use the Vantel name or logo. |

For special permissions: hola@capataz.cl. The bundled icons keep their own licenses (see `assets/iconos/licencias`).
