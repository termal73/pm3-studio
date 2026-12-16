#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ansi;
mod builds;
mod commands;
mod device;
mod export;
mod flasher;
// [A]
mod crash;
mod filedlg;
mod hf;
// [/A]
mod i18n;
mod icons;
// [B]
mod batch;
mod flipper;
mod keystore;
mod lf;
// [/B]
mod library;
mod linux_setup;
mod mifare;
mod mock;
// [C]
mod cardctx;
mod ndef;
mod trace;
mod transit;
// [/C]
mod parse;
mod platform;
mod session;
mod settings;
mod sysinfo;
mod theme;
mod ui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--linux-setup") {
        i18n::set_lang(i18n::resolve(i18n::LangPref::System));
        std::process::exit(linux_setup::run_cli(&args[1..]));
    }
    // [A]
    crash::install();
    crash::notify_previous();
    // [/A]
    if let Err(e) = ui::run() {
        eprintln!("pm3gui: {e}");
        std::process::exit(1);
    }
}
