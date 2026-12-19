//! Ajustes: cliente, modo de conexión, simulación, tema e idioma.

use super::widgets as w;
use super::App;
use crate::i18n::LangPref;
use crate::icons as ic;
use crate::session::Backend;
use crate::theme::ThemePref;
use crate::tr;
use eframe::egui::{self, RichText};

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.t.clone();
    let ctx = ui.ctx().clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        w::header(ui, &t, &tr!("nav-settings"));
        ui.set_max_width(760.0);
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("appearance"));
            egui::Grid::new("look").num_columns(2).spacing([18.0, 10.0]).show(ui, |ui| {
                ui.label(tr!("theme"));
                ui.horizontal(|ui| {
                    for (p, k) in [(ThemePref::System, "theme-system"), (ThemePref::Light, "theme-light"), (ThemePref::Dark, "theme-dark"), (ThemePref::Cyber, "theme-cyber")] {
                        if ui.selectable_label(app.settings.theme == p, tr!(k)).clicked() {
                            app.settings.theme = p;
                            app.settings.save();
                            app.apply_theme(&ctx);
                        }
                    }
                });
                ui.end_row();
                ui.label(tr!("language"));
                ui.horizontal(|ui| {
                    for (p, k) in [(LangPref::System, "lang-system"), (LangPref::Es, "lang-es"), (LangPref::En, "lang-en")] {
                        if ui.selectable_label(app.settings.lang == p, tr!(k)).clicked() {
                            app.settings.lang = p;
                            app.settings.save();
                            crate::i18n::set_lang(crate::i18n::resolve(p));
                        }
                    }
                });
                ui.end_row();
                if app.settings.theme == ThemePref::Cyber {
                    ui.label(tr!("cyber-effects"));
                    ui.vertical(|ui| {
                        if ui.checkbox(&mut app.settings.cyber_glow, tr!("cyber-glow")).changed() {
                            app.settings.save();
                        }
                        if ui.checkbox(&mut app.settings.cyber_scanlines, tr!("cyber-scanlines")).changed() {
                            app.settings.save();
                        }
                    });
                    ui.end_row();
                }
            });
        });
        ui.add_space(12.0);
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("client-section"));
            let detected = app.client();
            ui.label(RichText::new(detected.as_ref().map(|c| crate::platform::shown(&c.exe.to_string_lossy())).unwrap_or_else(|| tr!("err-no-client"))).monospace().color(if detected.is_some() { t.text } else { t.danger }));
            ui.horizontal(|ui| {
                // diálogo no bloqueante (crate::filedlg)
                if ui.add_enabled(!crate::filedlg::is_open_keyed("settings-client"), egui::Button::new(format!("{}  {}", ic::FOLDER_OPEN, tr!("choose-client")))).clicked() {
                    crate::filedlg::open_keyed(ui.ctx(), "settings-client", crate::filedlg::Pick::Open, rfd::FileDialog::new());
                }
                if let Some(p) = crate::filedlg::take_keyed("settings-client").and_then(|v| v.into_iter().next()) {
                    app.settings.client_path = Some(p);
                    app.settings.save();
                    app.load_build_catalog();
                    app.query_client_version();
                    app.restart_session();
                }
                if app.settings.client_path.is_some() && ui.button(tr!("auto-detect-client")).clicked() {
                    app.settings.client_path = None;
                    app.settings.save();
                    app.load_build_catalog();
                    app.restart_session();
                }
            });
            ui.label(RichText::new(tr!("catalog-source", src = app.catalog.source.as_str(), n = app.catalog.commands.len())).small().color(t.muted));
            ui.add_space(10.0);
            ui.label(tr!("backend"));
            for b in [Backend::Persistent, Backend::Spawn, Backend::Mock] {
                if ui.radio(app.settings.backend == b, b.label()).clicked() {
                    app.settings.backend = b;
                    app.settings.save();
                    app.restart_session();
                }
            }
            ui.add_space(8.0);
            if ui.checkbox(&mut app.settings.dry_run, tr!("dry-run-setting")).changed() {
                app.settings.save();
            }
            ui.label(RichText::new(tr!("dry-run-explain")).small().color(t.muted));
            super::device::override_settings(app, ui);
        });
        ui.add_space(12.0);
        // Tutorial y ayuda para principiantes.
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("learn-settings"));
            ui.horizontal(|ui| {
                if ui.button(format!("{}  {}", ic::GRADUATION_CAP, tr!("learn-open"))).clicked() {
                    app.set_section(super::Section::Learn);
                }
                if ui.button(tr!("learn-show-offer")).on_hover_text(tr!("learn-show-offer-tip")).clicked() {
                    app.settings.learn.offered = false;
                    app.learn.offer_hidden = false;
                    app.settings.save();
                }
            });
            ui.add_space(6.0);
            let mut show_help = !app.settings.learn.hide_help;
            if ui.checkbox(&mut show_help, tr!("learn-show-help")).changed() {
                app.settings.learn.hide_help = !show_help;
                app.settings.save();
            }
            ui.label(RichText::new(tr!("learn-show-help-explain")).small().color(t.muted));
        });
        ui.add_space(12.0);
        // Flipper Zero: solo lectura salvo que se active aquí.
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("fz-title"));
            if ui.checkbox(&mut app.settings.flipper_write, tr!("fz-allow-write")).changed() {
                app.settings.save();
            }
            ui.label(RichText::new(tr!("fz-allow-write-explain")).small().color(t.muted));
        });
        ui.add_space(12.0);
        // Modo mapa: desactivado por defecto; sin él no hay ninguna petición de red.
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("map-settings-title"));
            if ui.checkbox(&mut app.settings.map_enabled, tr!("map-enable-pref")).changed() {
                if !app.settings.map_enabled {
                    super::map::disable(app);
                }
                app.settings.save();
            }
            ui.label(RichText::new(tr!("map-enable-explain")).small().color(t.muted));
            ui.label(RichText::new(tr!("map-privacy")).small().color(t.muted));
            ui.add_space(4.0);
            if ui.button(format!("{}  {}", ic::TRASH, tr!("map-cache-clear"))).on_hover_text(tr!("map-cache-clear-tip")).clicked() {
                let n = crate::map::DiskCache::new(crate::map::DiskCache::default_dir(), crate::map::CACHE_CAP).clear();
                app.toast(tr!("map-cache-cleared", size = format!("{:.1} MB", n as f64 / 1_048_576.0)), super::ToastKind::Ok);
            }
        });
        ui.add_space(12.0);
        super::keystore::show(app, ui);
        ui.add_space(12.0);
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("sy-section"));
            super::sync::settings_card(app, ui);
        });
        ui.add_space(12.0);
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("sh-scheme-title"));
            ui.label(RichText::new(tr!("sh-scheme-explain")).small().color(t.muted));
            ui.add_space(4.0);
            let on = crate::platform::scheme_registered();
            ui.horizontal(|ui| {
                let (txt, c) = if on { (tr!("sh-scheme-on"), t.success) } else { (tr!("sh-scheme-off"), t.muted) };
                ui.label(RichText::new(txt).color(c));
                let res = if on {
                    ui.button(tr!("sh-scheme-remove")).clicked().then(crate::share::unregister)
                } else {
                    ui.button(format!("{}  {}", ic::LINK, tr!("sh-scheme-register"))).clicked().then(crate::share::register)
                };
                match res {
                    Some(Ok(())) => app.toast(if on { tr!("sh-scheme-removed") } else { tr!("sh-scheme-registered") }, super::ToastKind::Ok),
                    Some(Err(e)) => app.toast(tr!("sh-scheme-fail", err = e), super::ToastKind::Error),
                    None => {}
                }
            });
        });
        ui.add_space(12.0);
        crate::theme::card(ui, &t, |ui| {
            ui.set_width(ui.available_width());
            w::subheading(ui, &t, &tr!("data-folder"));
            ui.label(RichText::new(crate::platform::shown(&crate::platform::data_dir().to_string_lossy())).monospace().small());
            if ui.button(format!("{}  {}", ic::FOLDER_OPEN, tr!("open-folder"))).clicked() {
                crate::platform::open_external(&crate::platform::data_dir().to_string_lossy());
            }
            if cfg!(not(windows)) && ui.button(tr!("nav-setup")).clicked() {
                app.set_section(super::Section::Setup);
            }
        });
    });
}
