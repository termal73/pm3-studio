<p align="center">
  <img src="docs/logo.svg" width="120" height="120" alt="PM3 Studio logo">
</p>

<h1 align="center">PM3 Studio</h1>

<p align="center">A native desktop GUI for the <b>Proxmark3 Easy</b> and the Iceman/RRG client, on Windows and Linux.</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/termal73/pm3-studio" alt="License"></a>
  <a href="https://github.com/termal73/pm3-studio/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/termal73/pm3-studio/ci.yml?branch=main&label=CI" alt="CI"></a>
  <a href="https://github.com/termal73/pm3-studio/releases"><img src="https://img.shields.io/github/v/release/termal73/pm3-studio?include_prereleases" alt="Release"></a>
  <a href="#install"><img src="https://img.shields.io/badge/platform-Windows%20%7C%20Linux-blue" alt="Platforms: Windows and Linux"></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/rust-stable-orange?logo=rust" alt="Rust stable"></a>
</p>

<p align="center"><a href="README.md">Español</a> · <b>English</b></p>

<p align="center">
  <img src="docs/screenshots/dispositivo-oscuro.png" alt="PM3 Studio, Device section with the dark theme" width="900">
</p>

<p align="center">
  <a href="#features">Features</a> ·
  <a href="#supported-cards-and-protocols">Cards</a> ·
  <a href="#install">Install</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="#troubleshooting">Troubleshooting</a> ·
  <a href="#faq">FAQ</a>
</p>

## Features

- **Device**: port detection by USB VID/PID and reconnection on plug, unplug or port change (COM5 → COM6 after flashing). Version card (`hw version`) and antenna card (`hw tune`) with a verdict. On Linux, a "Fix it" panel with the exact command (group, udev rule, ModemManager, busy port).
- **LF 125/134 kHz**: parsed `lf search` and one panel per protocol with decoded fields, a validated encoder, three-step cloning (detect, write, verify by reading back) to T5577/Q5/EM4305, emulation and batch mode. T5577, EM4x05/4x50/4x70, Hitag and PCF7931 get their own panels (reads, passwords, guarded writes).
- **HF 13.56 MHz**: `hf search` and one panel per family with a decoded card sheet, a memory map with roles and actions grouped by intent. MIFARE Classic with live `autopwn`, "Clone to another card" right after it (detects the target magic card and suggests the method) and a hex sector editor; NTAG 424 DNA with local SUN verification; DESFire explorer; magic cards; APDU console; NDEF (read, compose, write).
- **Transit**: read Calypso/Intercode, Clipper, ORCA, Opal, myki, HSL/Waltti and the Suica family, with encrypted data flagged and the holder masked.
- **Dumps**: library with a list view (comfortable or compact), a table with sortable and hideable columns, and a grid that shows each card's sector map; folders, tags, favourites, a search that ignores spaces and colons in UIDs, remembered sort and grouping (date, type, folder, tag, UID), a preview without opening the editor (Space for a large view), rename (F2), duplicate, move by dragging onto a folder, delete to the system trash with Undo, multi-select with batch export, folder import that skips what you already have, and "Show duplicates". Compare two dumps (changed bytes side by side with a summary: UID, keys and permissions per sector, value blocks; export to TXT and CSV). Statistics by card type and by month, and Activity: a calendar, a last-year heatmap and a timeline of what you save, import, rename or delete (names and times only, never keys). Emulation (`eload` + `sim`) and export to binary, EML, Iceman JSON, Flipper `.nfc`, MCT, key dictionary and TXT, Markdown, HTML and PDF reports for any dump (keys masked unless you tick "Include keys"), plus Print.
- **Dump board and tree**: a Kanban view with columns by work status (To analyse, Missing keys, Ready to clone, Cloned; inferred on save from missing keys), by tag or by folder, where dragging a card changes its status, tag or folder; and a tree view Folder → card type → UID → dumps with counts, collapsible and keyboard-navigable. The status syncs with the NAS and appears in listing exports.
- **Dump map** (off by default; "Map mode (uses OpenStreetMap)" in Settings): each dump can have a typed place ("Office", "Garage"), an address and coordinates (typed, picked with a click on the map, or found with "Find on map" via Nominatim, only when pressed). Markers grouped by place with counts that select their dumps, a list of places without coordinates, and search and filters applied. Locations stay in the local index: they are not in share links, are not synced with the NAS, and listing exports only include the place name. OpenStreetMap tiles with an on-disk cache and attribution; with map mode off no network request is made.
  Data export of the selection: listing and block table as CSV (Excel-ready, formula-injection safe), plus JSON, XML and YAML listings, an Excel workbook (listing sheet plus one per dump) and an SQLite database; or everything in a single ZIP that keeps the folders, with optional reports and an optional password (`.zip.age`).
- **Backups** of the library: one `.zip` with dumps, folders, labels and (if ticked) keys, optional `age` encryption, restore that merges or replaces after verifying every file (the previous library is set aside and those folders are cleaned up automatically: the last 5 and those under 30 days old are kept, configurable), and automatic backups to a folder or NAS.
- **Share by link**: a `pm3studio://` link (and a QR code) with the dump encrypted, key inside, separate or password-protected; no server, and keys only if you tick them.
- **Synology download link**: uploads one or more dumps (a `.zip` for several) via WebDAV to a NAS folder and creates a File Station link (optional password and expiry, plus QR) with the DSM API; DSM password only in the system credential store, HTTPS by default, 2-step verification supported.
- **NAS sync**, two-way (dumps, labels and activity): works with any NAS via SMB/WebDAV, e.g. Synology; preview before the first run, conflicts kept side by side and deletions sent to the trash. Optional encryption at rest on the NAS with `age` (passphrase only in the system credential store).
- **Home**: "Place a card on the Proxmark" and one Identify button that searches 125 kHz and 13.56 MHz; for each card found, the next steps (Read, Clone, Emulate, Save) lead to the right panel. Quick picks for your favourite dumps.
- **Learn**: a hands-on tutorial in six lessons where you do every step in the real interface (also in demo mode, no Proxmark needed), a "What is this?" note on each section and a searchable glossary.
- **Flipper Zero alongside the Proxmark3** (not yet tested with a real Flipper): recognised by its USB ID (0483:5740) and run on its own thread; browses `/ext/nfc`, `/ext/lfrfid` and `/ext/picopass` over the Flipper CLI and imports into the library. Read only by default; when allowed in Settings, "Send to Flipper" stores a dump in the right folder and asks before replacing. Never touches the Flipper's firmware or settings.
- **Forms that fill themselves**: commands that load a dump (`cload`, `restore`, `eload`, `gload`…) come with the last dump you read or opened, its key file and the size, with a warning if the UID does not match.
- **Flipper Zero**: import `.rfid`, `.nfc` and `.picopass` with a per-file result.
- **Commands and console**: explorer for the commands in `commands.json` with typed forms, **Ctrl K** palette, Lua scripts, console with ANSI colours, history and Tab completion. Trace viewer with filters.
- **Firmware**: compares the installed build with the latest on proxmarkbuilds.org, downloads and extracts it (pure-Rust `.7z`) and guides the two-step flash (bootrom → fullimage) with a final check.
- **Safe by default**: every write shows the exact command and asks for confirmation; irreversible ones require typing a word. Dry-run mode never writes. EMV is masked. The app never ships or guesses keys.
- **Interface**: Spanish and English, Light, Dark, Cyberpunk and System themes, WCAG AA contrast checked in tests, custom title bar.

## Supported cards and protocols

Legend: ✓ supported · ~ partial or experimental · — no.
"Clone" on LF means writing the ID to a T5577, Q5 or EM4305. Anything the client build lacks is hidden or marked unavailable.

### LF (125/134 kHz)

| Card / protocol | Read | Write | Clone | Sim |
|---|:-:|:-:|:-:|:-:|
| HID Prox (Wiegand formats), AWID, ioProx, Indala, EM410x, FDX-B, Paradox, Viking, Pyramid, Keri, Gallagher, NexWatch, PAC/Stanley, Securakey, Noralsy, Jablotron, Presco, G-Prox II, Visa2000, Motorola, Destron (FDX-A), IDTECK, Nedap | ✓ | — | ✓ | ✓ |
| Trovan | ✓ | — | ✓ | — |
| Cotag | ✓ | — | — | — |
| TI / TIRIS (134 kHz) | ✓ | ~ | — | — |
| T5577 / Q5 | ✓ | ✓ | — | — |
| EM4x05 / EM4x69 | ✓ | ✓ | — | — |
| EM4x50 | ✓ | ✓ | — | ✓ |
| EM4x70 | ~ | ~ | — | — |
| Hitag 2 / Hitag S / Hitag µ | ✓ | ✓ | — | ✓ |
| PCF7931 | — | ✓ | — | — |

### HF (13.56 MHz)

| Card / family | Read | Write | Clone | Sim |
|---|:-:|:-:|:-:|:-:|
| MIFARE Classic Mini/1K/2K/4K | ✓ | ✓ | ✓ | ✓ |
| Magic cards (gen1a, gen2/CUID, gen3, gen4 GTU, GDM) | ✓ | ✓ | ✓ | — |
| NTAG / Ultralight | ✓ | ✓ | ~ | ✓ |
| NTAG 424 DNA | ~ | ~ | — | — |
| MIFARE DESFire EV1/EV2/EV3/Light | ~ | ~ | — | — |
| MIFARE Plus | ~ | ~ | — | — |
| iCLASS / Picopass (Legacy, SE, SR) | ~ | ~ | ~ | ✓ |
| ISO 15693 / ICODE (SLIX, SLIX2) | ✓ | ✓ | ~ | ✓ |
| ISO 14443-A (generic, APDU) | ✓ | — | — | ✓ |
| ISO 14443-B, SRIX / ST25TB | ✓ | ✓ | ~ | ~ |
| FeliCa / FeliCa Lite-S | ~ | ~ | — | ~ |
| LEGIC prime | ✓ | ✓ | ~ | ✓ |
| Topaz / Jewel | ✓ | ✓ | — | ✓ |
| ST25TA | ~ | ~ | — | ✓ |
| Fudan | ✓ | ✓ | — | — |
| LTO-CM | ✓ | ✓ | ~ | — |
| Thinfilm / NFC Barcode | ✓ | — | — | ✓ |
| CIPURSE | ~ | ~ | — | — |
| HID SEOS | ~ | — | — | — |
| Gallagher (HF) | ~ | — | — | — |
| EMV | ~ | — | — | — |
| eMRTD (passports) | ~ | — | — | — |

Notes: DESFire, MIFARE Plus SL3, NTAG 424, CIPURSE, iCLASS SE/SR and SEOS need keys, which you supply; without them only public information is read. FeliCa: unencrypted services only. EMV: masked, informational read; no cloning, payments, relay or CVV/PIN. eMRTD needs the document's BAC data. LEGIC advant is not supported by the client.

### Transit (read only)

| Card | Read | Write | Clone | Sim |
|---|:-:|:-:|:-:|:-:|
| Clipper, ORCA, Opal, myki, HSL/Waltti (DESFire) | ✓ | — | — | — |
| Calypso/Intercode (Navigo and other French networks, MOBIB, Lisboa Viva) | ✓ | — | — | — |
| Suica family (Suica, PASMO, ICOCA and the other Japanese IC cards, FeliCa) | ✓ | — | — | — |
| Oyster | ~ | — | — | — |

Encrypted data is flagged as unreadable without the operator's keys. Oyster: recognition only. Suica shows raw line and station codes (the station database is not bundled for licensing reasons).

## Install

### Downloads

| OS | File | Requirements |
|---|---|---|
| Windows 10/11 x64 | [`pm3-studio.exe`](https://github.com/termal73/pm3-studio/releases/latest/download/pm3-studio.exe) | None; no installer needed |
| Linux x86_64 | [`pm3-studio-linux-x86_64`](https://github.com/termal73/pm3-studio/releases/latest/download/pm3-studio-linux-x86_64) | glibc ≥ 2.35 (Ubuntu 22.04 or newer), X11 or Wayland |

Every release ships `SHA256SUMS`. Check it with `sha256sum -c SHA256SUMS` (Linux) or `Get-FileHash pm3-studio.exe` (PowerShell).

### Linux setup wizard

```sh
chmod +x pm3-studio-linux-x86_64
./pm3-studio-linux-x86_64
```

If no `proxmark3` client is found, a six-step wizard opens: system, dependencies, RRG source at the build's commit, compile, USB permissions and device test. Everything that needs privileges (packages via apt, dnf or pacman, the udev rule, the `dialout` or `uucp` group, disabling ModemManager) is batched into a single `pkexec` call, and the command is shown first. It also works from the command line:

```sh
./pm3-studio-linux-x86_64 --linux-setup [--mock] [--steps source,build] [--sha <commit>] [--firmware]
```

After being added to the group, log out and back in.

### Build from source

You need stable Rust (1.88 or newer, edition 2024).

```sh
git clone https://github.com/termal73/pm3-studio.git
cd pm3-studio
cargo build --release
```

On Debian/Ubuntu, first install the packages the CI uses:

```sh
sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev
```

The binary ends up in `target/release/pm3-studio` (`pm3-studio.exe` on Windows).

## Quick start

1. Plug in the Proxmark3 Easy over USB and open PM3 Studio. The **Device** section finds the port by itself.
2. **Client**: on Windows, go to **Firmware** and download the latest build from proxmarkbuilds.org (or pick an existing client in **Settings**). On Linux, follow the setup wizard.
3. If the version card says client and firmware differ, open **Firmware** and follow the flashing wizard (bootrom, then fullimage). It tells you when to unplug, hold the button and plug back in.
4. Check the antenna with `hw tune` in **Device** (≥30 V good, 20–30 V fair, <20 V weak).
5. Place a card and press search in **LF** or **HF**. Its family panel opens with what you can do with it.
6. Want to try it without hardware? Start with `PM3STUDIO_MOCK=1` or enable dry-run mode in **Settings**.

## Screenshots

<table>
  <tr>
    <td><img src="docs/screenshots/dispositivo-claro.png" alt="Light theme"></td>
    <td><img src="docs/screenshots/dispositivo-oscuro.png" alt="Dark theme"></td>
    <td><img src="docs/screenshots/dispositivo-cyberpunk.png" alt="Cyberpunk theme"></td>
  </tr>
  <tr>
    <td align="center">Light</td>
    <td align="center">Dark</td>
    <td align="center">Cyberpunk</td>
  </tr>
</table>

| LF 125 kHz | HID Prox LF panel |
|---|---|
| ![LF](docs/screenshots/lf.png) | ![HID Prox](docs/screenshots/lf-hid.png) |
| **HF 13.56 MHz** | **MIFARE Classic editor** |
| ![HF](docs/screenshots/hf.png) | ![MIFARE editor](docs/screenshots/mifare-editor-en.png) |
| **Transit (Calypso)** | **Dumps** |
| ![Transit](docs/screenshots/transporte.png) | ![Dumps](docs/screenshots/dumps-en.png) |
| **Trace** | **Console** |
| ![Trace](docs/screenshots/traza.png) | ![Console](docs/screenshots/consola.png) |
| **Firmware** | **Settings** |
| ![Firmware](docs/screenshots/firmware.png) | ![Settings](docs/screenshots/ajustes.png) |
| **Ctrl K palette** | **MIFARE editor, Cyberpunk theme** |
| ![Palette](docs/screenshots/paleta.png) | ![MIFARE editor, Cyberpunk](docs/screenshots/editor-mifare.png) |
| **Hands-on tutorial** | **Glossary** |
| ![Tutorial](docs/screenshots/tutorial-en.png) | ![Glossary](docs/screenshots/glossary-en.png) |

## Troubleshooting

| Symptom | OS | Fix |
|---|---|---|
| Port missing, or "Permission denied" on `/dev/ttyACM0` | Linux | **Fix it** panel in Device or the wizard's "Permissions" step (udev rule + `dialout`/`uucp` group); then log out and back in. |
| Port appears and disappears, or is busy right after plugging in | Linux | ModemManager is probing it: disable it from the wizard or the Fix it panel. |
| Open/save dialogs don't appear | Linux | Install `xdg-desktop-portal` and a backend (`xdg-desktop-portal-gtk` or `-kde`). |
| "proxmark3 client not found" | Windows, Linux | Pick the client folder in **Settings** or download a build in **Firmware** (Windows); on Linux, run the wizard. |
| "Client and firmware differ" | Windows, Linux | Flash the firmware from the same build as the client in **Firmware**. |
| Port changes after flashing (COM5 → COM6) | Windows | It is re-detected by VID/PID; otherwise force the port in **Settings**. |
| Flashing refused with "256 KB" | Windows, Linux | The board has 256 KB of flash and the current firmware does not fit; you need a 512 KB Easy. |
| Unreliable LF/HF reads | Windows, Linux | Check the `hw tune` verdict; below 20 V the antenna is weak or detuned. |
| Qt error when starting the client by hand | Windows | Run the client from PM3 Studio: it sets `HOME`, `QT_PLUGIN_PATH`, `PATH` and `MSYSTEM` for you. |
| Python scripts don't run | Windows | Python is not available in the proxmarkbuilds Windows build; use Lua scripts. |
| SmartScreen warns when opening the `.exe` | Windows | The binary is unsigned. Verify `SHA256SUMS` and choose "Run anyway". |

## FAQ

**Does it work with the Proxmark3 RDV4?**
It targets the Easy with `PM3GENERIC` firmware. With an RDV4 the session works and the "PM3GENERIC firmware on a RDV4" warning is shown as a note, but RDV4-specific features are not covered.

**What are the Easy's limits compared to the RDV4?**
- 256 KB or 512 KB of flash depending on the board; current Iceman firmware needs 512 KB and PM3 Studio refuses to flash 256 KB boards.
- No Bluetooth, no battery and no contact smartcard slot (`smart` commands and SAMs don't apply).
- Fixed antennas: 134 kHz performs worse than 125 kHz.
- Standalone modes depend on the firmware you flash; PM3 Studio doesn't configure them.

**Does it break DESFire, MIFARE Plus or SEOS?**
No. Those cards use AES/3DES with no practical attacks: without keys only public information is read, and the panel says so.

**Where is my data stored?**
In `%LOCALAPPDATA%\pm3-studio` (Windows) or `~/.local/share/pm3-studio` (Linux): settings, downloaded builds, dumps and keys. `PM3STUDIO_DATA_DIR` changes the folder (portable install).

**Does it talk to the Internet?**
Only to check and download builds from proxmarkbuilds.org, to fetch the RRG source and udev rule from GitHub in the Linux wizard, and to open changelogs on GitHub. The client session starts with `--incognito` (no client log or history).

**Honest limits**
- Python does not work in the proxmarkbuilds Windows build.
- ZX8211 is not available in the current client build.
- Transit cards are read only, with no CSV export.

## Goals and non-goals

**Goals**: make the Proxmark3 Easy approachable with a fast native interface in your language; show interpreted results instead of raw text; guard against accidental writes; track the official client by generating panels from its `commands.json`.

**Non-goals**: replacing the command-line client (the console and command explorer remain for everything else), maintaining a custom firmware, distributing third-party keys or key dictionaries, or being a tool for attacking other people's systems.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md). Report vulnerabilities privately as described in [SECURITY.md](SECURITY.md). To request a new card, use the "New card or protocol" issue template.

## Credits

- [RfidResearchGroup/proxmark3](https://github.com/RfidResearchGroup/proxmark3) (Iceman/RRG, GPL-3.0): client, firmware, command catalogue and the reference for LF, Wiegand, T55xx and Hitag encoding and USB descriptors.
- [proxmarkbuilds.org](https://www.proxmarkbuilds.org/): prebuilt client and firmware builds.
- [Flipper Zero firmware](https://github.com/flipperdevices/flipperzero-firmware) (GPL-3.0): `.nfc` and `.rfid` formats and transit card plugins. `.picopass` format per [bettse/picopass](https://github.com/bettse/picopass) (GPL-3.0).
- [Metrodroid](https://github.com/metrodroid/metrodroid) (GPL-3.0-or-later): transit decoders (Clipper, ORCA, Opal, HSL/Waltti, Suica, Calypso, Intercode, MOBIB, Lisboa Viva, EN1545).
- [egui / eframe](https://github.com/emilk/egui) (MIT/Apache-2.0): the UI.
- Bundled fonts: [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) (SIL Open Font License 1.1) and [Phosphor](https://github.com/phosphor-icons/homepage) icons (MIT). Their licences are in `assets/fonts/`.
- NFC Forum specifications (NDEF, RTD, Type 1/2/4/5) and NXP application notes (AN12196, AN10787).

## Disclaimer

PM3 Studio is an independent project. It is not affiliated with, sponsored by or endorsed by Proxmark, RRG/RfidResearchGroup or Flipper Devices. Trademarks belong to their respective owners.

## Responsible use

Use PM3 Studio only on cards and systems you own or are explicitly authorised to test, and comply with the law where you live. Cloning or emulating other people's credentials may be a crime.

## License

[GPL-3.0-or-later](LICENSE).
