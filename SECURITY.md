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
| Command injection into the client session | Central validation of every line sent to stdin: `session::check_line` (rejects control characters, and `;` in spawn mode) and `session::quote_path` / `path_is_safe` (rejects `"`, `;`, control chars). Form values go through `commands::value_is_safe`. `init_commands` skips an unsafe dump directory. |
| Root shell injection (Linux) | `linux_setup::shell_quote` for user, group and paths; permission rules are installed by a single `pkexec` call from one script; inline rules elsewhere. |
| Unvalidated build SHA | Hex-only `linux_setup::valid_sha` (7-40 chars) before use in scripts, paths or URLs; mock SHAs are ASCII-alphanumeric only and `source_dir_for` truncates by character. |
| Poisoned update cache | `BuildRef::is_valid` re-validates the cached name before it is used in any path or URL. |
| Download tampering and abuse | HTTPS-only agent, 512 MiB cap (`MAX_DOWNLOAD`), truncation check against Content-Length, TLS validation never disabled, the public basic-auth credentials of the build listing are never put in URLs, logs or error messages. |
| Hostile 7z archives | `builds::extract` uses `sevenz-rust2` with its safe path join (entries escaping the destination are rejected, covered by a real archive in the tests) and total-size, entry-count and memory limits. |
| Malformed or hostile files | Index bounds on block/page/sector numbers in the Flipper, MCT and JSON parsers; non-ASCII safe slicing; `sec_fuzz_parsers_no_panic` fuzz test over all parsers. |
| Secrets at rest | Keystore written with mode 0600 and directory 0700 on Unix (`keystore::write_private`). On Windows the keystore relies on the per-user profile ACL. |
| Secrets in history/logs | `settings::history_persistable` never persists lines with key/password options (including `--key=..`, `-kHEX`, `--oldkey`, `--newkey`, `-pHEX`), 12/32-hex key or trailer data, writes using `-d/--data`, or card numbers (`hf::mask::redact`). PAN data is masked in the UI and logs. |
| Memory safety | Safe Rust throughout; `unsafe` is limited to 3 Win32 FFI calls in `src/sysinfo.rs` (reviewed). |
| Dependencies | `cargo audit`: 0 vulnerabilities, 3 "unmaintained" warnings (`zbus_names`, `zvariant`, `zvariant_derive`; RUSTSEC-2026-0370/0371/0372), transitive Linux D-Bus dependencies of `rfd` / `accesskit`. |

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
  locked) leaves a partial library; the safety backup taken just before is
  the way back.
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
characters or Windows device names (`CON`, `NUL`, `COM1`...), and may only be
under `dumps/`, `keys/` or `library.json`. Caps: 20 000 entries, 64 MiB per
entry (enforced on bytes read, not on the declared size), 1 GiB in total.
Existing folders that resolve outside the dumps folder are refused. "Replace"
first saves the current library (keys included) to `backups-safety/` in the
data folder. Encrypted archives are decrypted in streaming to a private
temporary file in the data folder that is always deleted (also leftovers from
a crash on the next restore).

**Automatic backups** are off by default and run in a background thread.
Retention only deletes files named `pm3-studio-backup-YYYY-MM-DD-HHMM[-n].zip[.age]`.
For encrypted automatic backups the password is stored in the OS credential
store (Windows Credential Manager / Linux Secret Service via `keyring`) only if
the user opts in; otherwise the backup is skipped with a warning. The password
is never logged or written to the settings file, and in memory it is kept in a
zeroizing `SecretString` once handed to the worker thread.
