# PM3 Studio

Native desktop GUI (Rust + egui) for the **Proxmark3 Easy** running Iceman/RRG firmware (`PM3GENERIC`). One codebase for Windows and Linux. Spanish and English UI.

Versión en español: [README.md](README.md).

## Screenshots

![MIFARE Classic editor](docs/screenshots/mifare-editor-en.png)
![Device, dark theme](docs/screenshots/dispositivo-oscuro.png)
![Device, light theme](docs/screenshots/dispositivo-claro.png)
![Device, Cyberpunk theme](docs/screenshots/dispositivo-cyberpunk.png)
![LF 125 kHz](docs/screenshots/lf.png)
![HID Prox LF panel](docs/screenshots/lf-hid.png)
![HF 13.56 MHz](docs/screenshots/hf.png)
![MIFARE Classic editor, Cyberpunk theme](docs/screenshots/editor-mifare.png)
![Transit card (Calypso)](docs/screenshots/transporte.png)
![Dumps](docs/screenshots/volcados.png)
![Trace](docs/screenshots/traza.png)
![Console](docs/screenshots/consola.png)
![Firmware, light theme](docs/screenshots/firmware.png)
![Settings](docs/screenshots/ajustes.png)
![Ctrl+K palette](docs/screenshots/paleta.png)

The screenshots other than the first show the Spanish UI.

## Features

| Section | What it does |
|---|---|
| Device | Automatic port detection by USB VID/PID (`9AC4:4B8F` Iceman, `2D2D:504D` legacy firmware, `502D:502D`), reconnects on hot-plug or when the port changes (COM5 → COM6 after flashing). Version card (`hw version`: client, bootrom, OS, chip, flash usage) and antenna card (`hw tune`: LF 125/134 kHz and HF volts, optimal frequency and verdict: ≥30 V good, 20–30 V fair, <20 V weak; optimal far from 125 kHz = detuned). The "PM3GENERIC firmware on a RDV4" warning is shown as an info note. On Linux, a "Fix it" panel (dialout/uucp group, udev rule, ModemManager, busy port) with the exact command. |
| LF 125 kHz | `lf search` with a parsed result. One panel per LF protocol in the client (generated from `commands.json`): read, clone, simulate and brute force when the command exists, with typed forms. Pinned panels: HID, EM410x, Indala, AWID, FDX-B and T55xx (detect, dump with block roles, wipe). Every write asks for confirmation. |
| HF 13.56 MHz | `hf search` (UID, ATQA, SAK, PRNG, magic card). One panel per HF family with reads, simulation and honest-limits notes (DESFire, MIFARE Plus, iClass/SEOS, EMV, FeliCa, LEGIC). Full **MIFARE Classic**: `hf mf autopwn` with live per-key progress and cancel, coloured hex sector/block editor (UID, keys A/B, access bits, modified or unknown blocks), decoded access conditions, value blocks, open/save `.bin/.eml/.json/.nfc/.mct`, write to a regular card (`hf mf restore`), gen1a magic (`hf mf cload`, detected with `hf mf cgetblk`) or gen2 (`restore --force` with typed confirmation, or `csetblk` of the edited block). Mini/1K/2K/4K. |
| Dumps | Library in `%LOCALAPPDATA%\pm3-studio\dumps` (Linux: `~/.local/share/pm3-studio/dumps`): search, labels, delete, open in the editor, emulate (`eload` + `sim`). Single or batch export to binary, EML, Iceman JSON, Flipper `.nfc`, MCT, key dictionary, binary keys, TXT and HTML report. Import with content detection (also by dropping files or folders on the window). |
| Simulate | Every `lf … sim`, `hf … sim` and `brute` command with a form, live panel with timer, Stop button, device-button stop detection and recovered keys (mfkey) that can be saved to a user dictionary. |
| Commands | Explorer for the 896 commands in the build's `commands.json`: category tree, search, favourites and recents, a typed form per option (checkboxes, choices, length-checked hex, numbers, files), line preview, examples with "Fill with this example", confirmation for writes, "Send to console". Global palette with **Ctrl K**. Client Lua/cmd scripts with their header parsed (Python is not available in the Windows build and the UI says so). |
| Console | Free commands with ANSI output mapped to theme colours, persistent history (arrow keys) and Tab completion. |
| Firmware | Installed build vs the latest on proxmarkbuilds.org (checked automatically every 6 h, sidebar badge, "View changes" on GitHub, remind later/skip). Pure-Rust `.7z` download and extraction (`sevenz-rust2`) into `builds\<name>`, client switch and a two-step **flashing wizard** (bootrom → wait for the port with VID/PID re-detection and "unplug, hold the button, plug in" guidance → fullimage → `hw version` check), 256 KB boards refused, live log and dry-run mode. |
| Settings | Client (auto-detect or manual path), connection mode, dry run (never writes), theme, language, Cyberpunk effects, data folder. |
| Setup (Linux) | Six-step wizard: system, dependencies (pkexec), RRG source at the build's commit, compile, USB permissions (udev + group), device test. Also from the command line: `pm3-studio --linux-setup [--mock] [--steps source,build] [--sha <commit>] [--firmware]`. |

Themes: Light, Dark, Cyberpunk (cut corners, optional glow, optional scanlines) and System (follows the OS live). Honours the OS "reduce animations" setting. Custom title bar with Windows 11-style caption buttons (close turns red on hover), drag, double-click to maximize and resizable edges.

## Running

Windows: `dist\pm3-studio.exe`, no installation. It uses `C:\Users\<user>\Tools\proxmark3\rrg_other\client\proxmark3.exe` when present, the latest downloaded build, or the one chosen in Settings. The app sets the environment the client needs (`HOME`, `QT_PLUGIN_PATH`, `PATH` with `libs`, `MSYSTEM=MINGW64`) so the Qt plugin error never appears.

Linux (x86_64, glibc ≥ 2.35, e.g. Ubuntu 22.04): `dist/pm3-studio-linux-x86_64` (X11 or Wayland; file dialogs use GTK 3). Without an installed client it opens the setup wizard. `--mock` only simulates the privileged steps (dependencies, permissions, device); source and build are real unless `--sha mock…`. Building on Linux needs `build-essential pkg-config libgtk-3-dev libxkbcommon-dev`.

Build: `cargo build --release` (Rust 1.88 or later, edition 2024).

## Where things live

| What | Windows | Linux |
|---|---|---|
| Settings | `%LOCALAPPDATA%\pm3-studio\config.json` | `~/.local/share/pm3-studio/config.json` |
| Downloaded builds | `%LOCALAPPDATA%\pm3-studio\builds\rrg_other-YYYYMMDD-<sha>\` | `~/.local/share/pm3-studio/builds/` |
| Dumps and library | `%LOCALAPPDATA%\pm3-studio\dumps\`, `library.json` | same under `~/.local/share/pm3-studio/` |
| Update cache | `update_cache.json` | same |

`PM3STUDIO_DATA_DIR` overrides that folder (portable use or tests). `PM3STUDIO_MOCK=1` starts with the simulated device. The old `PM3GUI_*` variables are still accepted.

Coming from an earlier version (pm3gui)? On first start the app moves the `pm3gui` folder to `pm3-studio` and fixes the paths stored in the settings.

## Design decisions

**Persistent stdin session instead of a process per command.** Measured against the real device on COM6: `proxmark3.exe COM6 -c "hw version"` costs 913–928 ms every time (open port, load prefs, handshake); with one process fed through stdin, `hw version` answers in about 140 ms after a ~0.6 s start-up. The client accepts stdin commands reliably. Each command is followed by `rem PM3STUDIO_<n>`; the client echoes `remark: PM3STUDIO_<n>` once the previous command finished, so completion does not depend on the prompt. The session runs with `--incognito` (no log or history files) and `prefs set color --ansi`. Cancelling a long command (autopwn, simulation) kills the process and the session restarts by itself. Settings can switch to one process per command (`-c`) or to demo mode (recorded answers).

**The UI never blocks.** Session, downloads, extraction, flashing and the Linux wizard run on threads and post messages; every long task shows progress and can be cancelled.

**Data-driven coverage.** LF/HF panels, the explorer and Simulate are generated from the active build's `commands.json` (or the bundled one), so a client update adds commands without touching the app. Measured in tests: 896 commands, 3975 options, every one with its own widget (checkbox, choice list, validated hex/number or text).

**Writes are always confirmed.** Clone, write, wipe, restore and flash show the exact command first; irreversible ones (gen2 block 0) require typing a word. Dry run shows commands without sending them.

**Visual review without touching the desktop.** `PM3STUDIO_E2E=1` walks every section in all themes and both languages and saves screenshots of its own window via `ViewportCommand::Screenshot` (`PM3STUDIO_E2E_DIR`, `PM3STUDIO_E2E_ONLY=<section>`). It uses demo mode unless `PM3STUDIO_E2E_REAL=1`, which talks to the real device with read-only commands only.

<!-- [A] -->
## HF families

Each HF family has its own panel with the decoded card summary, a memory map with roles (UID, configuration, keys, locks, OTP, signature), actions grouped by intent (read, write, keys, irreversible, simulate, sniff) with the matching confirmation, and import/export in the client's and Flipper's formats where they exist.

- **MIFARE Classic** (Mini/1K/2K/4K), **NTAG/Ultralight**, **NTAG 424 DNA** (local SUN verification per AN12196 and an SDM setup wizard), **DESFire** EV1/EV2/EV3/Light (product from GetVersion, application and file explorer with plain-language rights, AID names from the client), **MIFARE Plus** (security level and variant), **iCLASS** (Legacy/SR/SE, SIO), **ISO 15693** (manufacturer, SLIX/SLIX2, AFI), **FeliCa** (systems, services, Lite-S), **LEGIC prime** (segments), **ISO 14443-B** and SRIX/ST25TB, **Topaz**, **CIPURSE**, **Fudan**, **Thinfilm** (NFC Barcode composer for simulation), **LTO-CM**, **Gallagher** and **SEOS** (info only).
- **Magic cards**: detected generation and its own commands with strong warnings.
- **EMV**: PAN, track 2 and cardholder masked in the summary, the console and reports; "Show" lasts for the session only. No batch export and no simulation.
- **14a APDU console** with ISO 7816 SW and BER-TLV decoding.
- What the Easy or the client can't do is stated in the panel (DESFire/Plus SL3/CIPURSE without keys, SEOS without a SAM, no smartcard slot).

**Credits.** Formats and decoders based on the RfidResearchGroup/proxmark3 client (Iceman, GPL-3.0), Flipper Zero file formats (flipperdevices, GPL-3.0), NXP application notes (AN12196 SUN, AN10787 MAD) and the client's DESFire AID catalogue.
<!-- /[A] -->

## Tests

`cargo test`: parsers for `hw version`, `hw tune`, `lf search`, `hf search` with real captured output, MIFARE (access bits, 1K/4K sector maps, value blocks), export/import round trips, real flashing logs, updates, settings, themes (contrast), i18n (key parity, plurals, used keys defined, no untranslated strings) and command-catalogue coverage.

## Limits

- Python does not work in the proxmarkbuilds Windows build.

<!-- [B] -->
## LF, Flipper, batch mode, keys and port

- **Per-protocol LF panels** (HID, EM4100, Indala, AWID, FDX-B, ioProx, Paradox, Viking, Keri, Gallagher, NexWatch, PAC, Securakey, Noralsy, Jablotron, Presco, Visa2000, Motorola, Cotag, IDTECK, Nedap, G-Prox II, Destron, Pyramid, TI, Trovan): decoded fields and printed numbers, validated encoder, clone to T5577/Q5/EM4305 in three steps (detect, write, verify by reading back), emulation, reader testing with safeguards, batch and Flipper `.rfid`. Each panel also has "All commands" for the protocol with its safeguards.
- **Memory chips**: full T5577 (status, blocks with `.bin`/`.json` export/import and restore to card, block 0 by field, password, recovery, wipe), EM4x05/4x50/4x70, Hitag 2/S/µ (default password 4D494B52), PCF7931. ZX8211 is listed as not available in this build.
- **Protected writes**: confirmation before writing, "I have saved the password/key" when changing them, typing "IRREVERSIBLE" for OTP and locks, and a read-back check at the end.
- **Flipper Zero**: import `.rfid`, `.nfc` and `.picopass` by folder, files or drag and drop, with a per-file result (imported, partial or unsupported and why) and actions (write, emulate, export).
- **Batch mode**: consecutive reads into a table exportable as CSV.
- **Saved keys** (Settings): per-family store under `keys/`; the app never ships, downloads or guesses keys.
- **Simulate**: quick forms for EM4100, HID, FDX-B and ISO 14443-A (ATQA/SAK as the firmware sets them).
- **Port**: detection by VID/PID (bootloader included), "Proxmark3 connected on COM6", a picker with readable names only when several are connected, the choice remembered by serial number, the same device followed when its port changes, `/dev/serial/by-id` on Linux and a manual override in Settings (off by default).

### Credits

- Flipper Zero formats per `documentation/file_formats/NfcFileFormats.md` and `LfRfidFileFormat.md` in flipperdevices/flipperzero-firmware (GPL-3.0), commit 430e9978c6e744e58a19f50d28df90b85cf31612.
- `.picopass` format per `picopass_device.c` in bettse/picopass (GPL-3.0), commit 793e4e6d15a4a9675aa683ca638872c4c01ef8a7.
- LF protocol encoding, Wiegand formats, T55xx, Hitag and USB descriptors per the RfidResearchGroup/proxmark3 client and firmware (GPL-3.0), commit da509461b734a61994f8e430e3151e9084bf9718.
<!-- /[B] -->
<!-- [C] -->
## Transit, NDEF, trace and forms (package C)

- **Transit** (HF, "Transit" family), read-only:
  - Clipper, ORCA, Opal, Myki, HSL/Waltti (DESFire);
  - Calypso/Intercode (Navigo and other French networks, MOBIB, Lisboa Viva);
  - the Suica family (Suica, PASMO, ICOCA and the other Japanese IC cards, FeliCa);
  - Oyster (recognition only).
  - Encrypted data is marked as unreadable without the operator's keys.
  - The holder is masked by default.
  - No CSV export. The report (masked JSON/HTML) is only saved when you ask for it.
- **NDEF**:
  - message reader and composer (URI, text, Smart Poster, Wi-Fi, vCard, AAR, MIME);
  - writing to Topaz (Type 1), NTAG/Ultralight (Type 2), Type 4 (DESFire, NTAG 424), ISO 15693 (Type 5), MIFARE Classic and MIFARE Plus, with a read-back check.
- **Trace**:
  - `trace list` table with protocol, direction and text filters;
  - save and load `.trace` files.
- **Commands and scripts**:
  - reviewable overrides in `assets/overrides/commands.json` and `scripts.json`;
  - typed forms for Lua scripts;
  - prefill from the last card read.
- Candidate cards for future versions: `docs/transit-candidatos.md`.

### Credits

- Flipper Zero firmware, commit `430e9978c6e744e58a19f50d28df90b85cf31612` (GPL-3.0). Plugins in `applications/main/nfc/plugins/supported_cards/`: `clipper.c`, `opal.c`, `myki.c` and `ndef.c`.
- Metrodroid, commit `b910c1806fd86aa545223baf1d21fc5afe68eee2` (GPL-3.0-or-later). Modules in `transit/`: `clipper`, `orca`, `opal`, `hsl` (with `data/waltti/regions.csv`), `suica`, `calypso`, `intercode`, `mobib`, `lisboaviva` and `en1545`.
- NFC Forum specifications: NDEF 1.0, URI RTD, Text RTD, Smart Poster RTD and the Type 1, 2, 4 and 5 tag specifications.
- Proxmark3 RRG/Iceman client da509461b: command catalogue, `hf calypso dump` format, `aid_desfire.json` and scripts.
- The Suica station database is not bundled: its provenance and licence are unclear. Raw line and station codes are shown.
<!-- /[C] -->
