# Contributing to PM3 Studio

Thanks for your interest. Issues and pull requests are welcome in Spanish or English.

Before you start, read the [Code of Conduct](CODE_OF_CONDUCT.md). Security issues go through private reporting, never public issues: see [SECURITY.md](SECURITY.md).

## Development setup

1. Install stable Rust (1.88 or newer; the crate uses edition 2024) with `rustup`, plus the `clippy` component.
2. On Debian/Ubuntu, install the native packages the CI uses:

   ```sh
   sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev
   ```

   Windows needs nothing beyond the MSVC toolchain that `rustup` sets up.
3. Build and run:

   ```sh
   cargo run
   ```

You don't need a Proxmark3 to work on most of the app; see the mock mode below.

## Checks before a pull request

All three must pass; the CI runs them on Windows and Ubuntu 22.04.

```sh
cargo build
cargo clippy --all-targets -- -D warnings
cargo test
```

The tests cover the parsers (with real client output under `tests/samples/`), MIFARE models, export/import round trips, flashing logs, settings, theme contrast, i18n and the command catalogue.

## Mock and end-to-end mode

| Variable | Effect |
|---|---|
| `PM3STUDIO_MOCK=1` | Starts with a simulated device; no hardware needed. |
| `PM3STUDIO_E2E=1` | Walks every section in all three themes and both languages and saves screenshots of the app's own window (no global input, no desktop capture). |
| `PM3STUDIO_E2E_DIR=<dir>` | Where the e2e screenshots go (default: a `pm3-studio-e2e` folder in the temp directory). |
| `PM3STUDIO_E2E_ONLY=<section>` | Limits the e2e run to one section. |
| `PM3STUDIO_E2E_REAL=1` | Uses the real device during e2e, with read-only commands only. |
| `PM3STUDIO_DATA_DIR=<dir>` | Uses a separate data folder (keeps your real settings and dumps untouched). |

Example (PowerShell):

```powershell
$env:PM3STUDIO_MOCK = "1"; $env:PM3STUDIO_DATA_DIR = "$env:TEMP\pm3s-dev"; cargo run
```

If you change the UI, attach before/after screenshots from the e2e mode to the pull request.

## Internationalisation (es + en)

- Every user-visible string goes through `tr!("key")`; never hard-code text in the UI.
- Strings live in Fluent files: `locales/es.ftl` and `locales/en.ftl` (core) and `locales/<area>/es.ftl` / `en.ftl` for `hf`, `lf` and `transit`.
- Add each new key to **both** languages in the same commit. Tests fail on missing keys, keys used in code but not defined, duplicate keys across areas, broken plurals and untranslated strings.
- Product and protocol names (MIFARE, DESFire, T5577…) are not translated.
- Keep the tone short and direct, and say honestly what the Easy or the client cannot do.

## Code style

- `cargo fmt` defaults; clippy with `-D warnings`.
- Nothing long-running on the UI thread: sessions, downloads, extraction and flashing run on threads and send messages back.
- Every write to a card or device shows the exact command and asks for confirmation; irreversible ones (OTP, lock bits, block 0 on gen2) require typing a word.
- Parsers must stay bounded and must not panic on malformed input (files and client output are untrusted).
- No new abstractions for single-use logic; match the surrounding module's patterns.
- Never commit keys, real card dumps, personal data or binaries. Test samples must be anonymised.
- Code comments may be in Spanish or English; keep them about *why*, not *what*.

## Adding a card family

**LF protocol**

1. Create `src/lf/<protocol>.rs` implementing `LfProtocol` (prefix, name, modulation, fields, `parse`, and `encode`/`args` if the client has `clone`/`sim`).
2. Register it in `lf::all()` in `src/lf/mod.rs`; add Flipper mapping if the protocol exists in `LfRfidFileFormat.md`.
3. Add `lf-desc-<protocol>` and any notes to `locales/lf/es.ftl` and `en.ftl`.
4. Add tests with real `lf search` / `reader` output and encoder vectors from the client. The catalogue tests check that the encoder's flags exist in `commands.json`.

**HF family**

1. Add a `FamilyDef` to `FAMILIES` in `src/hf/mod.rs` (panel, honest-limits key, trace protocol, Flipper support, batch).
2. Put the model and parser in `src/hf/<family>.rs`, and the panel in `src/ui/hf/` if `Panel::Generic` is not enough.
3. Classify any new command in `src/hf/actions.rs` (read, write, keys, irreversible, sim…). A coverage test fails if a client command is not reachable.
4. Add the `hf-limit-*` text and the rest of the strings in both languages, plus tests with real client output.

**Transit card**: add a decoder under `src/transit/`, cite the public implementation it follows (file and commit) in its header, keep it read only and mask the holder.

When you base code on another project, credit it (project, file, commit and licence) and make sure the licence is compatible with GPL-3.0-or-later.

## Commit conventions

- One logical change per commit, with the tree building and tests passing.
- Subject line in the imperative, short (about 70 characters), optionally prefixed by the area: `LF: …`, `HF: …`, `Flipper: …`, `Firmware: …`, `UI: …`, `Docs: …`, `CI: …`.
- The body explains why, and anything a reviewer can't see in the diff.
- Reference issues with `Fixes #123` when applicable.
- By contributing you agree that your contribution is licensed under GPL-3.0-or-later.
