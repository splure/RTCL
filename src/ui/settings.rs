//! The settings page: hotkeys, startup, display, appearance, data and quit.

use eframe::egui::{self, Event, Key};

use super::App;
use super::widgets::{card, check, display_font, heading, pal, pill, segmented};
use crate::hotkey::{self, Hotkey};
use crate::overlay;
use crate::profile::{Profile, Settings};
use crate::{lock, startup};

#[derive(Default)]
pub struct State {
    /// Which hotkey (0 = show/hide, 1 = next, 2 = previous, 3 = hold to hide) is waiting
    /// for a key press.
    capture: Option<usize>,
    /// A free combination to offer for the hotkey that could not be registered.
    suggestion: Option<(usize, Option<Hotkey>)>,
    confirm_reset: bool,
}

/// Left-aligned label in a fixed-width column, so controls line up.
fn row_label(ui: &mut egui::Ui, text: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(230.0, 24.0),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| ui.label(text),
    );
}

fn hotkey_at(settings: &Settings, index: usize) -> Option<Hotkey> {
    match index {
        0 => Some(settings.toggle_key),
        1 => Some(settings.next_key),
        2 => Some(settings.prev_key),
        _ => settings.hold_key,
    }
}

fn all_hotkeys(settings: &Settings) -> [Option<Hotkey>; 4] {
    std::array::from_fn(|i| hotkey_at(settings, i))
}

fn default_hotkey(index: usize) -> Option<Hotkey> {
    match index {
        0 => Some(Hotkey::default_toggle()),
        1 => Some(Hotkey::default_next()),
        2 => Some(Hotkey::default_prev()),
        _ => None,
    }
}

const THEMES: [(&str, &str); 3] = [("Auto", "System"), ("Light", "Light"), ("Dark", "Dark")];

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(640.0);
                ui.label(
                    egui::RichText::new("Settings")
                        .font(display_font(24.0))
                        .color(pal(ui).ink),
                );
                if !self.message.is_empty() {
                    ui.label(egui::RichText::new(&self.message).color(pal(ui).accent));
                }

                heading(ui, "Hotkeys");
                self.hotkey_row(ui, 0, "Show or hide the crosshair");
                self.hotkey_row(ui, 1, "Switch to the next profile");
                self.hotkey_row(ui, 2, "Switch to the previous profile");
                self.hotkey_row(ui, 3, "Hide while held");
                self.hotkey_options(ui);

                heading(ui, "Startup");
                self.startup_section(ui);

                heading(ui, "Display");
                self.monitor_section(ui);

                heading(ui, "Appearance");
                self.theme_section(ui);

                heading(ui, "Data");
                self.data_section(ui);

                heading(ui, "About");
                ui.weak(
                    "RTCL draws a transparent, click-through window over your screen. It never reads \
                     or touches a game. Some games and anti-cheats still restrict overlays, so check \
                     the rules of the games you play.",
                );
                ui.add_space(10.0);
                ui.weak("Closing this window keeps RTCL running in the tray.");
                if ui.add(pill("Quit RTCL")).clicked() {
                    self.overlay.quit();
                }
                ui.add_space(8.0);
            });
        });
    }

    fn hotkey_row(&mut self, ui: &mut egui::Ui, index: usize, label: &str) {
        let (key, ok, all) = {
            let state = lock(&self.shared);
            (
                hotkey_at(&state.settings, index),
                state.hotkey_ok[index],
                all_hotkeys(&state.settings),
            )
        };
        let capturing = self.settings.capture == Some(index);

        ui.horizontal(|ui| {
            row_label(ui, label);
            let text = if capturing {
                "Press keys...".to_owned()
            } else {
                key.map_or_else(|| "Not set".to_owned(), |k| k.label())
            };
            if ui
                .add(
                    egui::Button::new(text)
                        .corner_radius(super::widgets::PILL)
                        .selected(capturing),
                )
                .clicked()
            {
                self.settings.capture = if capturing { None } else { Some(index) };
            }
            let default = default_hotkey(index);
            if key != default {
                let reset = if default.is_some() { "Reset" } else { "Clear" };
                if ui.add(pill(reset)).clicked() {
                    self.set_hotkey(index, default);
                    self.message.clear();
                }
            }
        });

        if capturing {
            ui.weak("Hold Ctrl, Alt or Shift and press a key. Esc cancels.");
            let events = ui.input(|i| i.events.clone());
            for event in events {
                let Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat: false,
                    ..
                } = event
                else {
                    continue;
                };
                if key == Key::Escape {
                    self.settings.capture = None;
                    break;
                }
                match Hotkey::from_press(key, modifiers) {
                    Ok(hotkey) => {
                        let shared_with = all
                            .iter()
                            .enumerate()
                            .any(|(i, other)| i != index && *other == Some(hotkey));
                        if shared_with {
                            self.message = "Two actions can't share one hotkey.".into();
                        } else {
                            self.set_hotkey(index, Some(hotkey));
                            self.message.clear();
                        }
                        self.settings.capture = None;
                    }
                    Err(reason) => self.message = reason.into(),
                }
                break;
            }
        } else if !ok {
            self.hotkey_conflict(ui, index, &all);
        }
    }

    /// Says a combination is taken and offers one that is free right now.
    fn hotkey_conflict(&mut self, ui: &mut egui::Ui, index: usize, all: &[Option<Hotkey>; 4]) {
        let danger = pal(ui).danger;
        ui.label(
            egui::RichText::new(
                "Windows or another app already uses this combination, so it does nothing.",
            )
            .color(danger),
        );
        let cached = self.settings.suggestion.filter(|(i, _)| *i == index);
        let (_, suggestion) = cached.unwrap_or_else(|| {
            let taken: Vec<Hotkey> = all.iter().flatten().copied().collect();
            let found = hotkey::suggest(&taken);
            self.settings.suggestion = Some((index, found));
            (index, found)
        });
        if let Some(found) = suggestion {
            ui.horizontal(|ui| {
                ui.weak("Free right now:");
                if ui.add(pill(&format!("Use {}", found.label()))).clicked() {
                    self.set_hotkey(index, Some(found));
                }
            });
        } else {
            ui.weak("No free suggestion found. Press a different combination.");
        }
    }

    fn hotkey_options(&mut self, ui: &mut egui::Ui) {
        let (mut jump, mut nudge, ok) = {
            let state = lock(&self.shared);
            (
                state.settings.jump_keys,
                state.settings.nudge_keys,
                state.hotkey_ok,
            )
        };
        let before = (jump, nudge);
        check(ui, &mut jump, "Ctrl+Alt+1 to 9 jump to that profile");
        if !ok[4] {
            ui.label(
                egui::RichText::new("Some of these are taken by another app.")
                    .color(pal(ui).danger),
            );
        }
        check(
            ui,
            &mut nudge,
            "Ctrl+Alt+arrows move the crosshair by one pixel",
        );
        if !ok[5] {
            ui.label(
                egui::RichText::new("Some of these are taken by another app.")
                    .color(pal(ui).danger),
            );
        }
        if (jump, nudge) != before {
            {
                let mut state = lock(&self.shared);
                state.settings.jump_keys = jump;
                state.settings.nudge_keys = nudge;
                state.dirty = true;
            }
            self.overlay.reload_hotkeys();
        }
    }

    fn set_hotkey(&mut self, index: usize, hotkey: Option<Hotkey>) {
        {
            let mut state = lock(&self.shared);
            let settings = &mut state.settings;
            match (index, hotkey) {
                (0, Some(k)) => settings.toggle_key = k,
                (1, Some(k)) => settings.next_key = k,
                (2, Some(k)) => settings.prev_key = k,
                (3, k) => settings.hold_key = k,
                _ => {}
            }
            state.dirty = true;
        }
        self.settings.suggestion = None;
        self.overlay.reload_hotkeys();
    }

    fn startup_section(&mut self, ui: &mut egui::Ui) {
        let mut enabled = startup::is_enabled();
        let mut hidden = lock(&self.shared).settings.start_hidden;
        let (was_enabled, was_hidden) = (enabled, hidden);
        check(ui, &mut enabled, "Start RTCL when I sign in to Windows");
        check(ui, &mut hidden, "Start hidden in the tray");
        if (enabled, hidden) != (was_enabled, was_hidden) {
            {
                let mut state = lock(&self.shared);
                state.settings.start_hidden = hidden;
                state.dirty = true;
            }
            if !startup::set(enabled, hidden) {
                self.message = "Windows would not let RTCL change its startup entry.".into();
            }
        }
    }

    fn monitor_section(&mut self, ui: &mut egui::Ui) {
        let monitors = overlay::monitors();
        let device = lock(&self.shared).settings.monitor.clone();
        let labels: Vec<String> = monitors
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let main = if m.primary { " (main)" } else { "" };
                format!(
                    "{}: {} x {}{main}",
                    i + 1,
                    m.rect.right - m.rect.left,
                    m.rect.bottom - m.rect.top
                )
            })
            .collect();
        let mut chosen = overlay::pick(&monitors, &device)
            .and_then(|m| monitors.iter().position(|o| o.device == m.device))
            .unwrap_or(0);
        let before = chosen;
        ui.horizontal(|ui| {
            row_label(ui, "Show the crosshair on");
            egui::ComboBox::from_id_salt("monitor")
                .width(220.0)
                .show_index(ui, &mut chosen, labels.len(), |i| {
                    labels.get(i).cloned().unwrap_or_default()
                });
        });
        if chosen != before {
            {
                let mut state = lock(&self.shared);
                state.settings.monitor = monitors[chosen].device.clone();
                state.dirty = true;
            }
            self.overlay.refresh();
        }
    }

    fn theme_section(&mut self, ui: &mut egui::Ui) {
        let current = lock(&self.shared).settings.theme.clone();
        let current = if matches!(current.as_str(), "Light" | "Dark") {
            current
        } else {
            "System".into()
        };
        let options: Vec<(&str, &str)> = THEMES.to_vec();
        if let Some(picked) = segmented(ui, &options, current.as_str()) {
            ui.ctx().set_theme(super::theme_preference(picked));
            let mut state = lock(&self.shared);
            state.settings.theme = picked.into();
            state.dirty = true;
        }
    }

    fn data_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.add(pill("Open settings folder")).clicked()
                && let Some(dir) = Settings::dir()
            {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::process::Command::new("explorer").arg(dir).spawn();
            }
            if self.settings.confirm_reset {
                let text = egui::RichText::new("Erase everything?").color(pal(ui).danger);
                if ui
                    .add(egui::Button::new(text).corner_radius(super::widgets::PILL))
                    .clicked()
                {
                    self.reset_all(ui.ctx());
                    self.settings.confirm_reset = false;
                }
                if ui.add(pill("Cancel")).clicked() {
                    self.settings.confirm_reset = false;
                }
            } else if ui.add(pill("Reset all settings")).clicked() {
                self.settings.confirm_reset = true;
            }
        });
        ui.weak("Resetting removes every profile and hotkey change. It can't be undone.");
    }

    fn reset_all(&mut self, ctx: &egui::Context) {
        {
            let mut state = lock(&self.shared);
            state.settings = Settings {
                profiles: vec![Profile::default()],
                ..Settings::default()
            };
            state.dirty = true;
        }
        ctx.set_theme(egui::ThemePreference::System);
        self.history.stale = true;
        self.overlay.reload_hotkeys();
        self.overlay.refresh();
        self.message = "Settings were reset.".into();
    }
}
