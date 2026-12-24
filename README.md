<div align="center">

<img src="assets/logo/vantel-logo-verde-negro-1024.png" width="120" alt="Vantel logo">

# Vantel

**A bar, a dock and the apps you choose for Windows 10 and 11, in a single lightweight install.**<br>
Free and open source.

<br>

<a href="https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe"><img src="https://img.shields.io/badge/%E2%AC%87%20Download%20Vantel%20for%20Windows-2EDE96?style=for-the-badge&labelColor=0A110F&color=2EDE96" alt="Download Vantel for Windows" height="44"></a>

<sub>Windows 10 and 11 &nbsp;·&nbsp; one installer, 8 languages</sub>

<br>

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-30363D?style=flat-square)
![Written in Rust](https://img.shields.io/badge/Rust-30363D?style=flat-square&logo=rust&logoColor=white)
![License: GPL v3](https://img.shields.io/badge/License-GPL%20v3-30363D?style=flat-square)
[![Latest release](https://img.shields.io/github/v/release/vastadev/vantel?style=flat-square&color=2EDE96&labelColor=0A110F)](https://github.com/vastadev/vantel/releases/latest)

[Website](https://vantel.capataz.cl) &nbsp;·&nbsp; [Releases](https://github.com/vastadev/vantel/releases) &nbsp;·&nbsp; [Support the project](https://vantel.capataz.cl/#apoyar) &nbsp;·&nbsp; [Discord](https://discord.gg/8QFywycv9D) &nbsp;·&nbsp; [Leer en español](README.es.md)

</div>

---

## What you get

| | |
|---|---|
| **Notch** | Wi-Fi, sound, brightness, agenda, windows and music in a panel at the top center. |
| **Bar and dock** | Widgets, themes, icons and live wallpapers. The dock can replace the taskbar. |
| **Start menu and search** | Apps, files, math and unit conversion with Alt + Space. |
| **Vantel Files** | Tabs, dual panes, preview, tags, and archives that open like folders. |
| **Screenshots and recording** | Area, window or screen: annotate, copy text, or record MP4 with sound and microphone. |
| **Vantel Mail** | Email from any provider (IMAP, SMTP and JMAP): unified inbox, conversations, rules, snooze, send later and instant search. |
| **Vantel Downloads** | Multiple connections, torrents, magnet links and cloud folders. |
| **Vantel Video and Music** | Subtitles, synced lyrics, playlists and radio. |
| **Vantel Images** | Photos open instantly: rotate, copy, and send them to another app. |
| **Vantel PDF and Notes** | Read, edit, sign, merge and compress PDFs. Tabbed notepad. |
| **Convert and compress** | Images, video, audio, spreadsheets and documents, with nothing uploaded. ZIP, 7z and more. |
| **Send to…** | Pass files, screenshots and text between Vantel apps: to an email, a note, a to-do, the calendar or the shelf. |
| **Your PC** | Task manager, program updater, uninstaller and disk usage. |
| **Productivity** | Alarms, pomodoro, tasks, clipboard history and Google Calendar. |

Everything is available to everyone.

## Why a single install

- **You choose what to install.** Add or remove apps later from Settings.
- **One program of about 28 MB** instead of a dozen, each with its own installer and updater.
- **Rust and the graphics card.** Its windows do not embed a browser.
- **Each app runs only while you use it.** When you close it, it gives back its memory. No Windows services installed.
- **Your files are processed on your PC**: converting, signing or compressing uploads nothing.

## Your data stays with you

No accounts and no cloud: your data lives on your PC, and you can export your settings to a `.vantel` file to move them to another computer.

Vantel sends no usage data. It connects to the internet only for what each feature does: checking for updates (Vantel and your programs), the weather, support when you ask for it, what you download in Downloads, lyrics, radio and free music in Music and, if you turn it on, Google Calendar (directly between your PC and Google). The [privacy policy](PRIVACY.md) lists every service.

## Install

1. [Download the installer](https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe).
2. Run it and pick your language.

Updates are checked against an Ed25519 signature before they are installed.

### If Windows blocks the installation

- **"Windows protected your PC" (SmartScreen):** click **More info**, then **Run anyway**.
- **"Smart App Control" (Windows 11)** blocks the installer and has **no exception button**. The only way through is to turn it off: Windows Security > App & browser control > Smart App Control settings > Off. It is your decision. On recent Windows 11 updates you can turn it back on later; on older versions, turning it back on means reinstalling Windows.
- **Why it happens:** the installer does not have a paid publisher signature yet, so Windows does not know it. The code is public so you can review it, and every release ships a `Vantel-Setup.exe.sig` file next to the installer with its SHA256 so you can check your download (PowerShell: `Get-FileHash .\Vantel-Setup.exe`).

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

Vantel is free software under the [GNU GPL v3.0 or later](LICENSE): you can use, study, share and modify it, and any version you distribute must also be GPL with its source code.

The name "Vantel" and its logos are not covered by the license: if you publish a modified version, give it another name and logo (see [MARCA.md](MARCA.md)). The bundled icons keep their own licenses (see `assets/iconos/licencias`).

## Code signing policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committers and reviewers: [vastadev](https://github.com/vastadev)
- Approvers: [vastadev](https://github.com/vastadev)
- Privacy policy: [PRIVACY.md](PRIVACY.md)

**Current status:** releases are not signed yet. This policy will apply once SignPath Foundation approves the project. Until then, see [SECURITY.md](SECURITY.md) for how to check a download.
