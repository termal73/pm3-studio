# Security Policy

## Reporting a vulnerability

Please report vulnerabilities **privately** using GitHub Security Advisories:
open the repository's **Security** tab and choose **Report a vulnerability**.
Do not open a public issue or pull request for an unfixed vulnerability, and do
not post proof-of-concept files (for example a malicious `.nfc` or `.7z`)
publicly before a fix is released.

Acknowledgement is best-effort: this is a volunteer-maintained project, so
expect a first reply within roughly one to two weeks. Reports that include a
minimal reproducer (a file, a command line, or a test) are triaged fastest.

## Supported versions

Only the latest release and the current `master` branch (version 0.1.x) receive
security fixes. Older builds are not patched; please update first.

## Threat model summary

PM3 Studio is a desktop GUI (egui) that drives the RRG `proxmark3` client
through a stdin session, and on Linux can build the client and set up device
permissions through `pkexec`.

**Assets**

- RFID keys in the keystore, card dumps, card data (including EMV PAN and
  transit data).
- Host integrity, including root on Linux via the `pkexec` setup shell.
- Firmware flashed to the device.

**Trust boundaries**

- GUI to `proxmark3` client stdin (command construction).
- Files opened by the user to the parsers.
- Network (proxmarkbuilds, GitHub) to local download/extract/cache.
- App to `pkexec` root shell (Linux).
- App to disk (keystore, settings/history, crash logs).

**Untrusted inputs**

Flipper `.nfc` / `.rfid` / `.picopass`, MCT dumps, JSON dumps, `.eml`, `.bin`,
trace files, 7z archives, the update cache file, and card responses.

**Out of scope**

- A malicious `proxmark3` client binary or firmware that is already installed.
- An attacker with same-user local access to the machine.
- RF attacks that the tool performs by design (cloning, sniffing, brute force).
- Compromise of the proxmarkbuilds server (the project publishes no hashes; see
  Accepted risks).
- Raw commands the operator types into the console.

## Mitigations

| Risk | Mitigation (code) |
|---|---|
| Command injection into the client session | Central validation of every line sent to stdin: `session::check_line` (rejects control characters, and `;` in spawn mode) and `session::quote_path` / `path_is_safe` (rejects `"`, `;`, control chars). Form values go through `commands::value_is_safe` (which also rejects `;`, so form values and card pre-fills cannot split a command in persistent mode). `init_commands` skips an unsafe dump directory. |
| Root shell injection (Linux) | `linux_setup::shell_quote` for user, group and paths; permission rules are installed by a single `pkexec` call from one script; inline rules elsewhere. |
| Unvalidated build SHA | Hex-only `linux_setup::valid_sha` (7-40 chars) before use in scripts, paths or URLs; mock SHAs are ASCII-alphanumeric only and `source_dir_for` truncates by character. |
| Poisoned update cache | `BuildRef::is_valid` re-validates the cached name before it is used in any path or URL. |
| Download tampering and abuse | HTTPS-only agent, 512 MiB cap (`MAX_DOWNLOAD`), truncation check against Content-Length, TLS validation never disabled, the public basic-auth credentials of the build listing are never put in URLs, logs or error messages. |
| Hostile 7z archives | `builds::extract` uses `sevenz-rust2` with its safe path join (entries escaping the destination are rejected, covered by a real archive in the tests) and total-size, entry-count and memory limits. |
| Malformed or hostile files | Index bounds on block/page/sector numbers in the Flipper, MCT and JSON parsers; non-ASCII safe slicing; `sec_fuzz_parsers_no_panic` fuzz test over all parsers. |
| Secrets at rest | Keystore written with mode 0600 and directory 0700 on Unix (`keystore::write_private`). On Windows the keystore relies on the per-user profile ACL. |
| Secrets in history/logs | `settings::history_persistable` never persists lines with key/password options (including `--key=..`, `-kHEX`, `--oldkey`, `--newkey`, `-pHEX`), 12/32-hex key or trailer data, writes using `-d/--data`, or card numbers (`hf::mask::redact`). PAN data is masked in the UI and logs. |
| Memory safety | Safe Rust throughout; `unsafe` is limited to Win32 FFI calls, all reviewed: 3 in `src/sysinfo.rs`, `GetTimeZoneInformation`, `SHFileOperationW` and the `Reg*` calls in `src/platform.rs`, and `ShellExecuteW` (printing) in `src/report.rs`. |
| Dependencies | `cargo audit` (2026-12-17, 600 crates): 0 vulnerabilities, 7 "unmaintained" warnings: `zbus_names` (3.0.0, 4.3.5), `zvariant` and `zvariant_derive` (4.2.0, 5.15.1) (RUSTSEC-2026-0370/0371/0372), transitive Linux D-Bus dependencies of `rfd` / `accesskit`, and `basic-toml` 0.1.10 (RUSTSEC-2026-0374), used at compile time by `age`'s i18n proc-macros (`i18n-embed-fl`). No fixed upgrade is available for any of them. |

Regression tests are named `sec_*` and run with `cargo test sec_`.

## Accepted risks

- No publisher hash exists for proxmarkbuilds downloads, so authenticity rests
  on HTTPS and the server only.
- The downloaded client's SHA is not verified after extraction.
- The Windows keystore ACL is not tightened beyond the user profile defaults.
- The console and "extra args" fields pass operator text through by design.
- Positional values that start with `-`, typed by the operator, are not
  rejected and may be interpreted as options by the client.
- `;` is rejected in file paths even where it would be harmless (conservative
  trade-off, also in persistent mode).
- Linux `pkexec` tests only check script construction; they never run a real
  privileged shell.
- A backup restore in "Replace" mode that fails half-way (disk full, file
  locked) leaves a partial library; the previous dumps folder, moved aside
  to `backups-safety/dumps-<timestamp>` (plus the safety zip), is the way
  back. Moved-aside folders are never deleted automatically.
- Plaintext dumps exist briefly in a temporary file during an encrypted
  restore, in the same data folder that already holds them in clear.
- 7z traversal protection is verified by test against the library's behavior
  and still depends on `sevenz-rust2` staying correct.

## Library backups

Backups (Dumps → Backups) are one `.zip` with the dumps tree, companion files,
the library index and, only when ticked (off by default), the key store. A
`manifest.json` records the app version, counts and a SHA-256 per file.

**Encryption decision.** Optional password encryption uses the reviewed
[`age`](https://crates.io/crates/age) crate (passphrase recipient: scrypt +
ChaCha20-Poly1305 STREAM, versioned `age-encryption.org/v1` header); no custom
crypto. An encrypted `.zip.age` can be opened with the standard `age -d` CLI.
The alternative (Argon2id + XChaCha20-Poly1305 STREAM with our own header) was
rejected: it needs a format of our own and gains little; `age` plus `zip`,
`sha2` and `keyring` add about 560 KB (+3.4 %) to the Windows release binary.

**Threat model.** Encryption protects backups *at rest* on a NAS, network share
or USB drive: someone who copies the file cannot read dumps or keys without the
password, and any tampering, truncation or wrong password is detected
(authenticated STREAM, last-chunk check) before anything is written. It does
not protect against malware on the machine running PM3 Studio, a weak
password, or a stolen unlocked OS session (which can read the credential store).
Unencrypted backups get integrity checks only: manifest hashes catch accidental
corruption, not a deliberate rewrite of the manifest.

**Restore hardening.** Nothing is written until the whole archive has been
decrypted, authenticated and every entry checked against the manifest. Entry
names must be relative, without `..`, drive letters, backslashes, control
characters, Windows device names (`CON`, `NUL`, `COM1`, `COM¹`, `CON .json`...)
or 8.3 short-name aliases (`PROGRA~1`), must not be both a file and the parent
of another entry, and may only be
under `dumps/`, `keys/` or `library.json`. Caps: 20 000 entries, 64 MiB per
entry (enforced on bytes read, not on the declared size), 1 GiB in total.
Directory entries must be empty. The deepest existing ancestor of every target
is resolved before folders are created and the parent again afterwards; a path
that resolves outside the dumps folder (or a symlink at the file name) is
refused. "Replace" first saves the current library (keys included) to
`backups-safety/` in the data folder, then *moves* the current dumps folder to
`backups-safety/dumps-<timestamp>` instead of deleting it (if the move fails
and the safety zip was truncated, the restore stops before deleting anything).
The preview counts come from the verified entries, not from the manifest.
Encrypted archives are decrypted in streaming to a private temporary file
(unique name, never reused) in the data folder that is always deleted (also
leftovers from a crash on the next restore). On Unix backup files are created
0600 and `backups-safety/` is 0700. New encrypted backups use a fixed scrypt
work factor of 20; opening accepts at most 21 (2 GiB), so a hostile file
cannot demand many GiB of memory.

**Automatic backups** are off by default and run in a background thread.
Retention only deletes files named `pm3-studio-backup-YYYY-MM-DD-HHMM[-n].zip[.age]`.
For encrypted automatic backups the password is stored in the OS credential
store (Windows Credential Manager / Linux Secret Service via `keyring`) only if
the user opts in; otherwise the backup is skipped with a warning. The password
is never logged or written to the settings file, and in memory it is kept in a
zeroizing `SecretString` once handed to the worker thread.

## Sincronización (NAS sync)

Sync (Dumps → Sync) is off by default and fully user-configured: the code has
no built-in hosts, addresses or user names. Targets are a folder (SMB share or
mounted path) or a WebDAV server. The target holds `dumps/…`, `library.json`
(index with relative paths) and `.pm3-trash/`.

**Transport and credentials.** WebDAV uses `ureq` with rustls and the Mozilla
root store: certificates are always verified (there is no "ignore certificate
errors" switch; a self-signed NAS needs a real certificate, e.g. Let's
Encrypt). `https://` is required; `http://` is accepted only after the user
ticks an explicit warning. Redirects are not followed, so credentials are never
re-sent to another host. URLs with user info, queries or fragments are
rejected. The password is kept in memory for the session as a zeroizing
`SecretString` (the Basic `Authorization` header too) and is stored in the OS
credential store (`keyring`, one entry per target) only if the user opts in;
it never goes to the settings file or to error messages (network errors only
report the error kind, never the URL or headers).

**Untrusted remote input.** Everything the target returns is untrusted.
PROPFIND bodies are capped at 8 MiB and parsed by a small purpose-built reader
that rejects any `<!DOCTYPE>`/`<!ENTITY>` (no DTD, no external or recursive
entities), nesting deeper than 64 levels and unbalanced tags; only numeric and
the five predefined entities are decoded, and NUL is refused. `href`s on
another host or outside the configured base path are ignored. Every remote
name must pass the same validator as backup restore (relative, no `..`, no
drive letters, backslashes, control characters or Windows device names); names
starting with `.` (temporaries, trash) are skipped. Caps: 10 000 files,
2 000 folders, the same folder depth as the library, 64 MiB per file (enforced on bytes read, not on the
declared `Content-Length`). The remote index is sanitised (paths validated,
labels/notes/tags/UIDs truncated, entry and activity counts capped). Remote
names that differ only in case are skipped and reported, so they cannot
overwrite each other on a case-insensitive disk.

**Local writes and deletes.** Local paths are confined to the dumps folder
after resolving links (an existing folder that resolves outside is refused);
symlinks are never followed when listing. Every write, local or remote, goes to
a hidden temporary with a unique name next to the target, created with
`create_new` (an existing file or planted symlink is never followed or
truncated), and is then renamed (WebDAV: PUT to a temporary name, then MOVE;
only the expected HTTP status codes count as success, a 3xx is an error), so a cut connection never leaves a half-written
dump. Sync never hard-deletes user data: a file deleted on one side goes to the
OS trash on this computer, or to `.pm3-trash/<date>/` on the target. The only
`DELETE` requests are for the app's own temporary and connection-test files,
clear originals already encrypted and verified when NAS encryption is turned on,
and a DSM share upload whose link could not be created (see Auditoría v0.4.0).
A file changed on both sides is kept twice (the remote version as
"name (conflict YYYY-MM-DD)", siblings renamed together). The first sync with a
target, and any automatic sync that would delete more than 5 files, only shows
a preview and waits for confirmation. Per-target state
(`sync-state-<id>.json` in the data folder) holds paths, sizes, dates and
SHA-256 hashes, never file contents or credentials.

**Not covered.** Files on the NAS are stored in clear unless "Encrypt files on
the NAS (age)" is on (v0.4.0; see Auditoría v0.4.0 for what it does not hide). Anyone with write access to the share or WebDAV folder can
change what the other computers download; sync protects the integrity of the
transfer (TLS) and the local file system, not the trustworthiness of the
share's other users.

## Compartir por enlace (share by link)

A dump can be shared as a `pm3studio://import?d=<payload>[#k=<key>]` link (plus
a QR code when it fits). There is no server: everything travels inside the
link.

- **Format.** `payload` is base64url (no padding) of a 5-byte header (`P3S`,
  format version 1, mode) followed by an `age` ciphertext of the
  deflate-compressed content: a small JSON with metadata (card type, UID,
  label, original file name, sizes), the dump bytes and, only if ticked, the
  key file bytes.
- **Encryption.** Either a random X25519 key generated per link, or a
  passphrase (age scrypt, fixed work factor 18; opening accepts at most 20). With "key inside the link" (the default) the key
  follows `#k=`, so **the link alone gives full access to the dump**: anyone
  holding it can clone the card. "Link and key separately" hands out the key
  on its own so it can travel over a different channel; "password" needs the
  passphrase typed in.
- **Not quantum-safe.** age's post-quantum (ML-KEM hybrid) recipients are far
  too large to fit in a link, so X25519 was chosen on purpose. Treat shared
  links as protected against today's attackers only.
- **Keys excluded by default.** The key file (`-key.bin`) is only included
  when the "Include key file" box is ticked; imported keys go to the user key
  dictionary.
- **Strict parsing.** Links over 8 KB are rejected before decoding, the
  decompressed content is capped at 256 KB (compression bombs), the metadata
  is capped and validated, and file names must be plain names with a library
  extension (no paths, `..`, reserved or control characters, no Windows
  device names such as `CON.bin`). Imported files are written to a private
  staging folder under the app data folder (a fresh folder the app created
  itself, 0700, files created new with 0600 on Unix), go through the normal
  import (validation, de-duplication, caps) and the staging folder is always
  removed afterwards. The import preview shows the content type detected from
  the decrypted bytes, and a single link may add at most 2000 keys.
- **Persistence.** Links stay wherever they were pasted: chat histories,
  e-mail, the clipboard, QR photos. Revoking a link is not possible; share
  over private channels and prefer a password or a separate key for anything
  sensitive.
- **Nothing logged.** Links, keys and payloads are never written to logs or
  the activity log; the activity log only records "Shared" and the dump name.
  Link, key and password strings held by the app are wiped from memory when the dialog closes (best effort: egui text-edit buffers and the system clipboard may keep their own copies).
- **URL scheme is opt-in.** Settings → "pm3studio:// links" registers the
  scheme for the current user only (`HKCU\Software\Classes\pm3studio` on
  Windows, `~/.local/share/applications/pm3-studio-link.desktop` on Linux) and
  can remove it again. A link passed on the command line is validated with the
  same strict parser and only pre-fills the import dialog; nothing is imported
  without the user pressing Import.

## Auditoría v0.3.0 (2026-12-17)

Source review of v0.3.0 before release. Every fixed item has a `sec_*`
regression test (Unix-only tests are `#[cfg(unix)]` and were also run on Linux).

| Severity | Area | Finding | Status |
|---|---|---|---|
| Medium | Reports | Print PDF written to a shared fixed temp folder, following symlinks, default permissions | Fixed: private `print/` folder in the data folder (0700, file `create_new` 0600 on Unix) — `sec_print_dir_private` |
| Medium | Reports | Raw-bytes fallback ignored "keys hidden" (`.dic`, Flipper NTAG `.nfc`, `.picopass`, MFU `.bin`) | Fixed: NTAG/MFU routed to the page report (PWD/PACK masked), other raw bytes masked — `sec_report_raw_fallback_masks_keys` |
| Medium | Backups | "Replace" deleted the dumps folder after an incomplete safety backup | Fixed: folder moved to `backups-safety/dumps-<ts>`; file/folder prefix conflicts rejected — `sec_replace_rejects_file_dir_prefix_conflict`, `sec_replace_preserves_unbacked_files` |
| Medium | Backups / Share | scrypt work factor of encrypted input not capped (multi-GiB scrypt) | Fixed: backups write 20 / accept ≤ 21, links write 18 / accept ≤ 20 — `sec_backup_scrypt_work_factor_capped`, `sec_share_scrypt_work_factor_capped` |
| Medium | Share | Link file names could be Windows device names (`CON.bin`) | Fixed — `sec_share_rejects_device_names` |
| Medium | Sync | Folder-target temporaries and test file created with `File::create` at predictable names (symlink follow) | Fixed: `create_new` + unique names — `sec_sync_tmp_existing_not_truncated`, `sec_sync_tmp_symlink_not_followed` |
| Medium | Sync | `conflict_name` panicked on non-ASCII case folding (Kelvin sign) | Fixed — `sec_sync_conflict_name_non_ascii_suffix_no_panic` |
| Low | Batch / Export | CSV formula defusing missed `\t`/`\r`/`\n` and leading spaces/NBSP | Fixed — `sec_batch_csv_defuses_tab_cr_lf`, `csv_quoting_and_injection` |
| Low | Export | YAML strings did not escape C1 controls and U+FFFE/U+FFFF | Fixed — `sec_yaml_str_escapes_c1_and_noncharacters` |
| Low | Backups / Sync | `safe_rel` missed `COM¹`-style names, `CON .json` and 8.3 aliases | Fixed — `safe_paths` |
| Low | Backups | Restore resolved only the immediate parent (ancestor symlink) | Fixed — `sec_restore_ancestor_symlink` |
| Low | Backups | Directory entries with data bypassed the size cap | Fixed — `sec_dir_entry_with_data_rejected` |
| Low | Backups | Preview showed unverified manifest counts | Fixed — `sec_preview_counts_from_entries` |
| Low | Backups | Backup file 0644 / folders 0755; predictable restore temp file | Fixed — `sec_backup_file_perms`, `sec_tempfile_private_never_reuses` |
| Low | Library | Trash/rename siblings followed symlinks; `to_trash` resolved the full path | Fixed — `sec_siblings_skip_symlinks`, `sec_trash_path_does_not_follow_symlink`, `sec_trash_path_resolves_parent_only` |
| Low | Library | Case-only rename could overwrite another file on case-sensitive file systems | Fixed — `sec_rename_case_only_does_not_overwrite_other_file` |
| Low | Sync | WebDAV accepted 3xx/unexpected status codes as success | Fixed — `sec_webdav_requires_expected_status` |
| Low | Sync | Truncated local scan (> 10 000 files) could download over / trash unscanned local files | Fixed — `sec_sync_truncated_scan_keeps_unscanned` |
| Low | Sync | Remote activity log names/timestamps not sanitized | Fixed — `sec_sync_sanitize_remote_activity` |
| Low | Sync UI | URL with `user:pass@` persisted; session password kept after target change | Fixed — `sec_sync_url_userinfo_not_persisted`, `sec_sync_target_change_forgets_session_password` |
| Low | Share | Staging folder could reuse/remove a pre-existing folder; default permissions | Fixed — `sec_share_staging_never_reuses_existing_dir` |
| Low | Flipper | CLI reply parsing desynced on content ending in the prompt / after oversize reads | Fixed — `sec_flipper_content_ending_in_prompt_keeps_sync`, `sec_flipper_resyncs_after_oversize_read` |
| Low | HF | MFU pwdgen UID and NTAG 424 SUN key sent as typed instead of normalized hex | Fixed — `sec_pwdgen_sends_normalized_uid`, `sec_sun_key_is_normalized` |
| Low | Dumps | Compare read files without a size cap | Fixed — `sec_read_capped_refuses_big_files` |
| Low | Library | Library index saved non-atomically (two instances) | Fixed — `sec_library_save_is_atomic` |
| Low | Startup | Non-UTF-8 command-line arguments panicked | Fixed (`args_os`, lossy); no test (process startup) |
| Low | Commands | `;` accepted in form values (persistent mode splits on `;`) | Fixed — `sec_value_is_safe_rejects_semicolon` |
| Low | Diff | Diff CSV cells not defused (`--` cells) | Fixed — `sec_diff_csv_defuses_missing_cells`. Trailer keys stay in the diff export: that flow has no "show keys" choice (accepted) |
| Low | Share | Import preview trusted the link's claimed kind; no key cap | Fixed (link imports only, 2000 keys) — `sec_share_import_kind_and_key_cap` |

### Accepted risks (v0.3.0)

- Sync folds names with `to_lowercase`; NTFS case aliases beyond that (e.g.
  `ς`/`σ`) are not detected.
- Sync re-list stamp race: another writer's change between our PUT and the
  re-list may be recorded as already synced.
- SMB/NFS folder targets: a symlink swapped in between the check and the read
  (TOCTOU) is not prevented (no `O_NOFOLLOW` on reads).
- Planted future-dated backup names on a shared NAS can push real backups out
  of retention.
- `SecretString` reallocation and egui text buffers may keep unzeroized copies
  of passwords.
- The proxmark3 client splits lines on `;` in persistent mode: form values are
  covered by `value_is_safe`; the raw console stays operator-controlled by design.
- Share links created by older versions on a machine whose scrypt calibration
  exceeded 20 (and backups above 21) no longer open; they show the
  "damaged link" / wrong-password error.
- Folders moved aside by "Replace" (`backups-safety/dumps-<ts>`) are not
  cleaned up automatically.
- With keys hidden, raw-byte reports of unrecognized files show all bytes
  masked (no key layout is known for them).
- Diff exports include trailer keys in full (no "show keys" choice in that flow).
- The 2000-key cap applies to share-link imports only, not to regular file
  imports.

## Auditoría v0.4.0 (2026-12-20)

Source review of the v0.4 changes (`25489e3..b439ea5`: NAS encryption, DSM
share links, map view, work status) before release. Every fixed item has a
regression test unless noted.

| Severity | Area | Finding | Status |
|---|---|---|---|
| Medium | Sync (encryption) | Turning encryption on for a clear NAS moved the clear originals to `.pm3-trash`, where nothing purged them: dumps and keys stayed readable on the NAS | Fixed: each original is encrypted, the `.age` copy is read back and decrypted to the same bytes, then the clear file is deleted (not trashed); a one-time notice (es/en) says NAS snapshots / network recycle bin may still hold old copies — `crypt_migrates_plain_remote_and_dedupes_on_plaintext`, `sec_crypt_rejects_plain_injected_after_key` |
| Medium | Sync (encryption) | With the key already on the NAS, clear files were still accepted (and re-encrypted by us): anyone with write access but no passphrase could inject dumps or an index | Fixed: once the key exists, a clear file is accepted only if it is one this computer last synced in clear (same path, size and stamp: an interrupted migration); any other is not downloaded or touched and is reported ("clear file on an encrypted target"); a clear copy shadowed by an encrypted one is never read and is deleted — `sec_crypt_rejects_plain_injected_after_key` |
| Low | Sync (encryption) | scrypt cap on opening the key was 20 while the app always writes 18 | Fixed: cap = 18. No test (constant) |
| Low | Sync (encryption) | Key creation race: two computers enabling encryption at once could overwrite each other's key (files encrypted with the losing key become unreadable) | Fixed: create-if-absent (`create_new` on folders; WebDAV PUT to a temporary + `MOVE` with `Overwrite: F`, 412 = exists); if it already exists, the other key is read and used — `sec_crypt_key_race_never_overwrites` |
| Low | Sync (encryption) | File names, folders and sizes remain visible on the NAS | Documented in the encryption tip (es/en) and below (accepted) |
| Low | Map | The first view auto-zoomed to 16 around stored places and downloaded those tiles without a click, while the texts said only a typed address leaves the computer | Fixed: automatic fit capped at zoom 10 (city scale); `map-off-body` / `map-privacy` (es/en) now say that viewing the map downloads the tiles of the area shown — `projection_round_trip_and_tiles` |
| Low | Map | Tile PNG decoded before the size check (only the image crate's 512 MiB default `max_alloc`) and decoded twice | Fixed: `ImageReader` with `Limits` (≤ 512×512, `max_alloc` 4 MiB), decoded once — `sec_map_tile_decode_limits` |
| Low | DSM | With NAS encryption on, the upload went through the encryption wrapper (`<name>.age`), the link for `<name>` failed and the file was orphaned | Fixed: DSM uploads always use the plain target (the recipient needs the file in clear); if the link cannot be created the uploaded file is deleted — `sec_dsm_upload_uses_plain_target` |
| Low | DSM | The upload folder accepted the root and `dumps/…`, so a shared `.zip` (maybe with keys) could land in the synced tree on every computer | Fixed: empty folder and a first segment `dumps`, `library.json`, `.pm3-trash` or the key file (also `*.age`) are rejected — `dsm_prefs_host_and_paths` |
| Low | DSM | Links accepted invisible/bidi characters; `http://` links were shown without warning | Fixed: U+200B–200F, U+202A–202E, U+2066–2069 and U+FEFF rejected; warning (es/en) under a non-HTTPS link — `dsm_prefs_host_and_paths` |
| Info | DSM | A worker that ended without replying left the dialog busy forever | Fixed: a closed channel is a failure with a message. No test (UI) |
| Info | DSM | `.zip` entry names included library folder names | Fixed: file names only, collisions renamed `name (2).ext` — `sec_dsm_zip_names_flat_and_unique` |
| Info | Sync (encryption) | A file whose `.age` would exceed the 64 MiB cap was uploaded and then refused on download by every other computer | Fixed: rejected on upload ("too big") — `sec_crypt_upload_over_cap_rejected` |
| Info | Library / Sync | A status from a newer version made the whole remote index fail to parse, and a failed parse was treated as an empty remote index and overwritten | Fixed: unknown status reads as the default one; an unreadable remote index stops the sync with a clear error and is not overwritten — `sec_sync_unreadable_remote_index_not_overwritten` |
| Info | Map | Backups keep place names, addresses and coordinates (in clear if the backup has no password) | Documented in `map-privacy` (es/en) and below (accepted) |

`cargo clippy --all-targets -- -D warnings`: clean. `cargo test`: 499 passed.
`cargo audit` (600 crates): no vulnerabilities; 7 allowed "unmaintained"
warnings, all in transitive Linux D-Bus / build dependencies with no fixed
upgrade (`basic-toml` RUSTSEC-2026-0374, `zbus_names` RUSTSEC-2026-0371,
`zvariant` RUSTSEC-2026-0370, `zvariant_derive` RUSTSEC-2026-0372).

### Accepted risks (v0.4.0)

- NAS encryption hides contents only: file names (with their library folders),
  approximate sizes, dates and the number of files stay visible on the NAS.
- Clear copies from before encryption may survive in NAS snapshots, the
  network recycle bin or `.pm3-trash` folders written by older versions; the
  app shows a one-time notice but cannot purge them.
- After an interrupted migration, a second computer that never synced those
  files in clear reports them as foreign until the first computer finishes.
  A clear index left by an interrupted migration is reported once, not
  migrated; it is deleted on the next sync, once the new encrypted index
  shadows it.
- Anyone with write access to an encrypted NAS can still delete or roll back
  `.age` files or the key (integrity of each file is protected, completeness of
  the set is not).
- Viewing the map sends the visible tile coordinates (and so the area of the
  stored places, at city scale on open) to tile.openstreetmap.org.
- Backups (and the local library index) keep places, addresses and coordinates;
  unencrypted backups store them in clear.
- The DSM upload is deleted when link creation fails, but not if the app is
  closed between the upload and the link request.
