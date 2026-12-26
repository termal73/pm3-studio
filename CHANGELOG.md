# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.4.1] - 2026-12-26

### Security

- A failed or cancelled extraction of a downloaded build no longer counts as installed: it is extracted to `<name>.partial` and renamed only when complete; leftovers and the damaged archive are deleted. A build counts as installed only with both firmware images and the client, so folders left half-done by older versions are downloaded again.
- `--unlock-bootloader` is passed only when flashing the bootrom image, not the full image.

## [0.4.0] - 2026-12-20

### Added

- **Kanban view** in the dumps library: columns by a new per-dump work status (To analyse / Missing keys / Ready to clone / Cloned), or by tag or folder (selector above the board). Dragging a card (or the selection) to another column changes its status, moves it between tags, or moves it to the folder with the same safe move as the sidebar (companion files included). Compact cards (name, type, UID, star), click to select and preview, column counts, search and filters respected, horizontal scroll when narrow.
- **Tree view**: Folder → card type → UID → dumps, with counts at every level; arrows move, Right/Left expand and collapse, Enter opens a dump or toggles a group; Ctrl+click on a group selects all its dumps for bulk actions; expansion state is remembered.
- **Map view** in the dumps library (off by default: "Map mode (uses OpenStreetMap)" in Settings; while off the view only explains the feature and no network request is ever made). Each dump can have a location — a typed place ("Office", "Garage"), an optional address and optional coordinates — set from the context menu, the preview pane or the bulk bar, by typing "lat, lon", by clicking the map, or with "Find on map" (Nominatim, only on explicit click, at most one request per second). Markers are grouped by place with counts and clicking one selects its dumps for the preview; places without coordinates are listed under "Not on the map"; search and filters apply. Tiles come from tile.openstreetmap.org with the `PM3-Studio/<version>` User-Agent, only the visible ones (no prefetch, two connections), a 64 MB on-disk cache in the data folder (with "Clear map cache") and the "© OpenStreetMap contributors" attribution. Demo mode and e2e draw a placeholder grid instead. Locations live only in the local library index (now version 3, migrated automatically): never in share links, stripped from the index uploaded to the NAS and ignored if a remote index carries them, kept in local backups (they are your own copy), and in CSV/Excel/JSON/XML/YAML/SQLite listings only as the place name (no address or coordinates). No new crates (`walkers` 0.68 supports egui 0.38 but pulls in tokio, reqwest and an alpha HTTP cache with no size cap; a small slippy-map on the existing `ureq` was used instead).
- **Synology DSM share links**: "NAS link (Synology)" in a dump's context menu and the bulk bar uploads the dump (one file as is; several, or with key files, in a `.zip` built like the ZIP export) through the existing WebDAV client to a chosen folder on the NAS, then creates a File Station download link with the DSM Web API (`SYNO.API.Info` discovery → `SYNO.API.Auth` login with `format=sid` → `SYNO.FileStation.Sharing` create with optional link password and expiry date → logout, always after a successful login; login happens before the upload so a wrong password or a pending 2-step code leaves nothing on the NAS). The URL is shown with a QR code. DSM server, port, user and upload folder live in Sync → Configure; the DSM password only in the system credential store. HTTPS by default, `http://` only after an explicit warning; every call is a POST without redirects, so the password and the session id never appear in a URL, and they are kept as secrets that never reach `Debug` output, errors or the activity log. DSM error codes (common, Auth 400-410 including 2-step verification, which shows a code field, and FileStation file and sharing errors 2000-2002) map to friendly Spanish/English messages. Tested with a mocked transport; no real NAS calls.
- **Work status** per dump: stored in the library index (now version 2; old indexes are migrated and the status is inferred: missing keys → "Missing keys", otherwise "To analyse"), new dumps get it on import, editable from the context menu, an optional "Status" table column, included in NAS sync (last writer wins with the `edited` timestamp; older snapshots without status don't count as a change) and in CSV/Excel/JSON/XML/YAML/SQLite listings.
- **Encryption at rest for NAS sync** (off by default; Sync → Configure → "Encrypt files on the NAS (age)"): dumps and the index are stored on the SMB folder or WebDAV server as `<name>.age` and decrypted on download; on this computer they stay in clear. The passphrase lives only in the system credential store (never on disk, in settings or in logs) and protects, with age scrypt, a random age key (hybrid post-quantum) kept on the target as `pm3-studio-key.age`, so scrypt runs once per sync instead of once per file and every computer with the same passphrase can read the files. Hashes, comparisons, dedupe and the index merge work on the plaintext. A wrong passphrase stops the sync before anything is read or written ("Test connection" also checks it); encrypted files without their key, or an encrypted target with encryption turned off, are refused with a clear message; a damaged encrypted file fails on its own without touching the local copy. A target with clear files from before is migrated on the next applied sync (each file is encrypted, the encrypted copy is verified and the clear original is deleted); the preview changes nothing. Tested on folders and on the mock WebDAV server.

### Changed

- **Automatic cleanup of `backups-safety/dumps-<ts>`**, the folders a backup Replace sets the previous library aside in: at startup and after each Replace, a folder is deleted only if it is not among the last N (default 5) **and** is older than the set number of days (default 30); the one just created is never touched, only real folders whose name matches `dumps-<digits>` or `dumps-<digits>-<n>` exactly inside that directory are considered, symlinks (and junctions) are neither followed nor deleted, and a symlinked `backups-safety` is ignored. Both values are in Backups → Automatic backups ("Folders set aside by Replace").
- **Key cap on file imports**, 20000 keys (enough for the main RRG client dictionaries, e.g. the ~2500-key `mfc_default_keys.dic`; share links keep their stricter 2000-key limit): importing a key dictionary or a dump with a key list into the library, into the key store or from the Flipper browser keeps only the first 20000 keys and says how many were dropped; key files over 1 MB are rejected with a clear message before being read in full. The key store saves once per imported file instead of once per key, and key-list parsing no longer slows down quadratically on huge files.

### Fixed

- The `lib-export` e2e screenshot now shows the export dialog also without `PM3STUDIO_DATA_DIR`: the demo state of every `lib-*` capture is prepared even when the sample library is not written (before, the function returned early and the dialog never opened).

### Security

- Security review of the v0.4 changes (see SECURITY.md, "Auditoría v0.4.0").
- NAS encryption: turning it on for a clear NAS now deletes each clear original after its encrypted copy is read back and verified (before, originals went to `.pm3-trash` and stayed readable); a one-time notice reminds that NAS snapshots or the network recycle bin may still hold old copies.
- NAS encryption: once the key is on the NAS, clear files are no longer accepted (only this computer's own files from an interrupted migration); others are reported and left untouched, so nobody without the passphrase can inject dumps or an index.
- NAS encryption: the key is created only if absent (no overwrite when two computers enable encryption at once); scrypt cap on opening it lowered to the written factor (18); files whose encrypted size would exceed 64 MiB are rejected on upload; the tip now says file names and sizes stay visible.
- Sync: a remote index that cannot be read (e.g. a status from a newer version) is no longer treated as empty and overwritten; unknown statuses read as the default.
- Map: the automatic first view zooms to city scale at most (10); tile PNGs are decoded once with size and memory limits (512×512, 4 MiB); privacy texts now say that viewing the map downloads the tiles of the area shown and that backups keep places.
- DSM share links: uploads always go in clear through the plain WebDAV target even with NAS encryption on (before, the link failed and an orphan `.age` was left); the uploaded file is deleted if the link cannot be created; the upload folder can no longer be the root or inside the synced tree (`dumps`, index, trash, key); links with invisible/bidi characters are rejected and `http://` links show a warning; `.zip` entries are flat file names; a worker that dies no longer leaves the dialog busy.

## [0.3.0] - 2026-12-17

### Added

- **Excel, SQLite and ZIP exports**: the Export dialog adds an Excel workbook (`.xlsx`, `rust_xlsxwriter`: a "Dumps" sheet with autofilter, column widths and real dates, plus one sheet per dump with its blocks coloured by type like the editor; safe unique sheet names, user text always written as text, never formulas) and an SQLite database (`rusqlite`, bundled: `dumps`, `tags`, `blocks` and `activity` tables, parameterized inserts only, written to a temporary file and renamed). "Export as ZIP" packs the selection into one `.zip` keeping the library folders, in the chosen file or report format, optionally with a PDF or HTML report per dump, and with an optional password it becomes an `age`-encrypted `.zip.age` (same encryption as backups). Keys stay masked unless "Include keys" is ticked.
- **Data exports**: the Export dialog now groups formats as Reports / Data / Files and adds a CSV listing (name, type, UID, date, folder, tags, favourite, known keys, source) and a CSV block table (block, sector, hex, ASCII, block type), plus JSON, XML and YAML listings with optional blocks, for one dump or a selection, built on the report model. Keys stay masked unless "Include keys" is ticked. CSV is UTF-8 with BOM, `;` in Spanish and `,` in English, RFC 4180 quoting, and fields starting with `= + - @`, tab or CR are prefixed with `'` against formula injection; XML and YAML are hand-written with full escaping (every YAML string double-quoted), no new crates.
- **Dump reports and printing**: TXT, Markdown, HTML and PDF reports for any dump (MIFARE Classic 1K/4K with sector map, value blocks and colour-coded block table; NTAG/Ultralight page map and NDEF; LF decoded IDs; other types as raw bytes), for one dump or a whole selection, from a new Export dialog in the library (format, "Include keys" with a cloning warning, one PDF for all or one per dump). Keys are masked by default in every report format. HTML is a single self-contained file (embedded CSS, no scripts, light/dark) with every field escaped; PDF is pure Rust (`pdf-writer`) with JetBrains Mono embedded. "Print" in the preview pane, the row context menu and the MIFARE editor sends a temporary PDF to the system printer (Windows print verb, falling back to the default viewer; `lp` or `xdg-open` elsewhere).
- **Share by link**: "Share" in the dump preview, the row context menu and the MIFARE editor creates a `pm3studio://` link (and a QR code when it fits) with the dump encrypted with `age`: key inside the link (default), link and key separately, or a password. The key file is left out unless ticked. "From link" in the library toolbar pastes a link, asks for the key or password if needed, previews type, UID, label, size and key file, and imports through the normal import. No server involved; nothing about the link is logged (the activity log records only "Shared"). Optional `pm3studio://` link registration in Settings (current user only).
- **NAS sync** (off by default): two-way sync of the dumps tree and the library index with a folder (SMB share such as `\\nas\share\pm3-studio`, or a mounted path) or a WebDAV server (e.g. Synology WebDAV Server), HTTPS by default. "Sync now" in the library toolbar plus optional sync on start, on close and every N minutes, in the background. Per-target state decides who changed what: a change on one side is copied, a deletion goes to the other side's trash (`.pm3-trash` on the NAS), and a dump changed on both sides keeps both, the remote one as "name (conflict YYYY-MM-DD)", listed with Open and Compare. Labels, notes and favourites merge last-writer-wins, tags and activity merge as a union. Preview ("5 to upload, 2 to download, 1 conflict, 0 deletions") before the first sync and when an automatic sync would delete more than 5 files. WebDAV password only in the OS credential store on request.
- **Library backups**: "Create backup" writes one `pm3-studio-backup-YYYY-MM-DD-HHMM.zip` with the dumps tree, companion files, the library index (labels, tags, favourites, activity) and, only if ticked, the key store, plus a manifest with a SHA-256 per file. Optional password encryption with `age` (`.zip.age`, opens with `age -d`). "Restore backup" previews the contents, verifies every hash and rejects unsafe paths, then merges (identical dumps skipped) or replaces (current library saved first). Automatic backups (off by default) to any folder or network share on close and/or every N days, keeping the last N; encrypted ones only with the password saved in the OS credential store on request.
- **Home**: task-oriented start page ("Place a card on the Proxmark") with one Identify button that searches 125 kHz and then 13.56 MHz, shows each card found and its next steps (Read, Clone, Emulate, Save) leading to the right panel, plus quick picks for favourite or recent dumps. The app now opens here.
- **Compare two dumps**: select two in the library and press Compare; changed bytes are highlighted side by side, with a plain summary (UID, keys and permissions per sector, value blocks before and after, data blocks), "only changes", N/P and F7/Shift+F7 to jump, swap, and TXT/CSV export. Non-MIFARE files are compared byte by byte.
- **Statistics** in the library: totals (dumps, 13.56 MHz, 125 kHz, favourites, tags), a bar chart by card type and dumps saved per month over the last 12 months.
- **Activity**: month calendar (week starts on Monday in Spanish) with a dot on days with dumps, a last-year heatmap, and a timeline with day headers and filter chips (saved, imported, renamed, moved, duplicated, deleted, restored, exported, sent to Flipper). Click a day to filter. The log lives in the library index, stores only names and times (never keys or card data) and is capped at 2000 events.

### Changed

- Backups: leftover `.part` files from an interrupted backup are cleaned up before the next one, and a backup that hits the 10,000-file cap now says so (toast and automatic-backup status) instead of stopping silently.
- Learn: the "Connect the Proxmark" and "Identify a card" lessons now start from Home, and identifying uses its Identify button (LF and HF in one go).

### Fixed

- Compare: a sector with no data on one side (`--`, unknown keys) is reported as "No data in B for sectors 14, 15 (unknown keys)" instead of as changed keys or permissions.

## [0.2.0] - 2026-12-17

### Added

- **Learn**: hands-on tutorial with six lessons (connect, identify, MIFARE Classic, dumps, simulate and clone, console) whose steps advance on real app events, with a non-modal guide that highlights the real control; offered once on first run, practice in demo mode, progress saved in settings. Nothing in it writes to a card.
- "What is this?" notes on ten sections (collapsible, can be hidden in Settings) and a searchable glossary of 37 terms with links from the UI.
- File arguments of commands that load a dump (`hf mf cload`, `restore`, `eload`, `gload` and similar) are prefilled with the last dump read or opened, its key file and size flag, with a note, a Clear button and a UID mismatch warning.
- MIFARE Classic: "Clone to another card" placed right after key recovery, with target detection and one recommended method; disabled methods explain why.
- **Flipper Zero** next to the Proxmark3 (untested on real hardware): detected by USB 0483:5740, own worker thread, storage CLI browser for `/ext/nfc`, `/ext/lfrfid` and `/ext/picopass`, import into the library, opt-in "Send to Flipper" with overwrite confirmation; paths confined to those folders, names validated, 256 KB size cap, replies parsed as untrusted; simulated Flipper for demo mode and tests. Flipper `.rfid` files are now library entries.
- **Dumps library**: list (comfortable or compact), table (sortable, resizable, hideable columns) and grid views over one model; folders with counts and drag and drop, tags with autocomplete, favourites (also first in command file pickers), forgiving UID search with highlights and an "N of M" count, remembered sort and "Group by"; preview pane and Space quick look with a sector key map; rename (F2) with validation that keeps key and companion files together; duplicate; delete to the system trash with a 10 second Undo; multi-select with batch export (names from labels, never overwrites), move and tagging; recursive import with size and count caps that skips content already in the library and never moves the originals; "Show duplicates" by content or UID.

### Changed

- MIFARE Classic dump editor redesigned: toolbar with file, UID, size and modified state; one-row sector strip with key and change markers; hex grid with an offset header, ASCII column and row actions on hover; one access table with a single plain-language summary.
- Simulate: "Start simulating" is always visible and explains on hover why it cannot run yet; the full list of client simulations moved under a collapsed "Advanced" header with descriptions first. Review notes in `docs/UX.md`.
- Write confirmations show file names instead of full paths (full command on hover, click to copy) and state plainly that block 0 (UID) is overwritten.

### Fixed

- MAD: "Decode with the client" now runs on the open dump and shows its output; the demo dump has a valid MAD CRC.

## [0.1.0] - 2026-12-16

First public release.

### Added

- **Device**: port detection by USB VID/PID (Iceman, legacy firmware and bootloader), hot-plug reconnection that follows the device by serial number when the port changes, `hw version` and `hw tune` cards with an antenna verdict, RDV4 note, and a Linux "Fix it" panel (group, udev rule, ModemManager, busy port).
- **Client session**: persistent `proxmark3` process over stdin with a `rem` sentinel per command, `--incognito`, cancellation and automatic restart; alternative one-process-per-command and demo modes.
- **LF**: parsed `lf search`; panels for 26 protocols (HID, EM410x, Indala, AWID, FDX-B, ioProx, Paradox, Viking, Pyramid, Keri, Gallagher, NexWatch, PAC, Securakey, Noralsy, Jablotron, Presco, G-Prox II, Visa2000, Motorola, Cotag, Destron, IDTECK, Nedap, TI, Trovan) with validated encoders, three-step cloning to T5577/Q5/EM4305, emulation and reader brute force where the client supports it; T5577, EM4x05/4x50/4x70, Hitag 2/S/µ and PCF7931 chip panels with guarded writes.
- **HF**: family framework with decoded card sheets, memory maps with roles and intent-grouped actions; MIFARE Classic (`autopwn` with live progress, hex sector editor, access conditions, value blocks, magic gen1a/gen2 writes), NTAG/Ultralight, NTAG 424 DNA with local SUN verification and an SDM setup wizard, DESFire EV1/EV2/EV3/Light explorer, MIFARE Plus, iCLASS, ISO 15693, FeliCa, LEGIC prime, ISO 14443-B/SRIX, Topaz, CIPURSE, Fudan, Thinfilm, LTO-CM, Gallagher, SEOS, EMV (masked) and magic cards; APDU console with ISO 7816 status words and BER-TLV decoding.
- **Transit** (read only): Calypso/Intercode (Navigo, MOBIB, Lisboa Viva), Clipper, ORCA, Opal, myki, HSL/Waltti, the Suica family and Oyster recognition, with masked holder data.
- **NDEF**: parser, composer (URI, text, Smart Poster, Wi-Fi, vCard, AAR, MIME) and writer for tag types 1, 2, 4 and 5, MIFARE Classic and MIFARE Plus, with read-back.
- **Trace** viewer for `trace list` with filters, and `.trace` save/load.
- **Dumps** library with search, labels, emulation and export to binary, EML, Iceman JSON, Flipper `.nfc`, MCT, key dictionaries and TXT/HTML reports; content-based import and drag and drop.
- **Flipper Zero** import of `.rfid`, `.nfc` (v1 to v4) and `.picopass` with a per-file result.
- **Batch mode** with CSV export and a per-family user **keystore**.
- **Commands** explorer generated from the build's `commands.json` with typed forms, overrides, examples, favourites, Lua script forms and a **Ctrl K** palette; ANSI console with history and Tab completion.
- **Firmware**: update check against proxmarkbuilds.org, pure-Rust `.7z` download and extraction, client switching and a two-step flashing wizard with port re-detection; 256 KB boards are refused.
- **Linux setup wizard** (also `--linux-setup` on the command line): dependencies, RRG source at the build's commit, compilation, USB permissions via a single `pkexec` call, and device test.
- Spanish and English UI (Fluent), Light, Dark, Cyberpunk and System themes with WCAG AA contrast tests, custom title bar, non-blocking file dialogs and a crash report.
- Mock (`PM3STUDIO_MOCK=1`) and self-screenshotting end-to-end (`PM3STUDIO_E2E=1`) modes.
- Security hardening: central validation of commands sent to the client, bounded parsers and `SECURITY.md`.
- Project documentation, issue templates, CI (Windows and Ubuntu 22.04) and a release workflow with `SHA256SUMS`.

[Unreleased]: https://github.com/termal73/pm3-studio/compare/v0.4.1...HEAD
[0.4.1]: https://github.com/termal73/pm3-studio/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/termal73/pm3-studio/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/termal73/pm3-studio/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/termal73/pm3-studio/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/termal73/pm3-studio/releases/tag/v0.1.0
