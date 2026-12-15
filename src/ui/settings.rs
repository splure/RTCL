//! The settings page: hotkeys, startup, display, appearance, data and quit.

use eframe::egui::{self, Event, Key};

use super::App;
use super::widgets::{card, check, display_font, heading, pal, pill, segmented};
use crate::hotkey::Hotkey;
use crate::overlay;
use crate::profile::{Profile, Settings};
use crate::{lock, startup};

#[derive(Default)]
pub struct State {
    /// Which hotkey (0 = show/hide, 1 = next profile) is waiting for a key press.
    capture: Option<usize>,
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
        let (key, ok) = {
            let state = lock(&self.shared);
            let key = if index == 0 {
                state.settings.toggle_key
            } else {
                state.settings.next_key
            };
            (key, state.hotkey_ok[index])
        };
        let capturing = self.settings.capture == Some(index);

        ui.horizontal(|ui| {
            row_label(ui, label);
            let text = if capturing {
                "Press keys...".to_owned()
            } else {
                key.label()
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
            let default = if index == 0 {
                Hotkey::default_toggle()
            } else {
                Hotkey::default_next()
            };
            if key != default && ui.add(pill("Reset")).clicked() {
                self.set_hotkey(index, default);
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
                        let other = {
                            let state = lock(&self.shared);
                            if index == 0 {
                                state.settings.next_key
                            } else {
                                state.settings.toggle_key
                            }
                        };
                        if hotkey == other {
                            self.message = "Both actions can't share one hotkey.".into();
                        } else {
                            self.set_hotkey(index, hotkey);
                            self.message.clear();
                        }
                        self.settings.capture = None;
                    }
                    Err(reason) => self.message = reason.into(),
                }
                break;
            }
        } else if !ok {
            ui.label(
                egui::RichText::new(
                    "Another app already uses this combination. Pick a different one.",
                )
                .color(pal(ui).danger),
            );
        }
    }

    fn set_hotkey(&mut self, index: usize, hotkey: Hotkey) {
        {
            let mut state = lock(&self.shared);
            if index == 0 {
                state.settings.toggle_key = hotkey;
            } else {
                state.settings.next_key = hotkey;
            }
            state.dirty = true;
        }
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
