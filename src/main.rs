#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ansi;
mod builds;
mod commands;
mod device;
mod export;
mod report;
mod datax;
mod zipx;
mod flasher;
mod crash;
mod filedlg;
mod hf;
mod i18n;
mod icons;
mod batch;
mod flipper;
mod keystore;
mod lf;
mod backup;
mod library;
mod map;
mod linux_setup;
mod mifare;
mod mock;
mod cardctx;
mod dumpctx;
mod ndef;
mod trace;
mod transit;
mod activity;
mod diff;
mod tutorial;
mod parse;
mod platform;
mod preview;
mod session;
mod settings;
mod share;
mod sync;
mod sysinfo;
mod theme;
mod ui;
#[cfg(test)]
mod sec_parse;

fn main() {
    // `args()` aborta con argumentos que no son UTF-8: se convierten con pérdida.
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args.first().map(String::as_str) == Some("--linux-setup") {
        i18n::set_lang(i18n::resolve(i18n::LangPref::System));
        std::process::exit(linux_setup::run_cli(&args[1..]));
    }
    crash::install();
    crash::notify_previous();
    if let Err(e) = ui::run() {
        eprintln!("pm3-studio: {e}");
        std::process::exit(1);
    }
}
