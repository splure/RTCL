//! The settings window: a top bar with three pages.

mod designer;
mod home;
mod profiles;
mod settings;
mod widgets;

use eframe::egui::{self, Align, Color32, Layout, RichText};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

use crate::overlay::{self, Overlay};
use crate::profile::Profile;
use crate::{Shared, lock};
use widgets::{PILL, display_font, pal, primary};

const MAX_HISTORY: usize = 100;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Designer,
    Profiles,
    Settings,
}

/// What the designer asks the app to do with the undo history.
pub enum Action {
    Undo,
    Redo,
}

/// Undo and redo for the profile being edited.
#[derive(Default)]
struct History {
    index: usize,
    committed: Profile,
    undo: Vec<Profile>,
    redo: Vec<Profile>,
    /// Set when the profile list changed under us, so the history no longer applies.
    stale: bool,
}

pub fn run(shared: Shared, start_hidden: bool) -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([980.0, 700.0])
        .with_min_inner_size([860.0, 580.0]);
    if start_hidden {
        viewport = viewport.with_visible(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "RTCL",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, shared, start_hidden)))),
    )
}

fn theme_preference(name: &str) -> egui::ThemePreference {
    match name {
        "Light" => egui::ThemePreference::Light,
        "Dark" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

pub struct App {
    shared: Shared,
    overlay: Overlay,
    window: isize,
    page: Page,
    history: History,
    designer: designer::State,
    profiles: profiles::State,
    settings: settings::State,
    /// Short feedback line such as "Code copied."
    message: String,
    /// Frames left in which the window is kept hidden after a hidden start.
    hide_frames: u8,
    /// The page the entrance animation is running for, and when it started (seconds).
    page_shown: Page,
    page_started: f64,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, shared: Shared, start_hidden: bool) -> Self {
        widgets::setup_style(&cc.egui_ctx);
        cc.egui_ctx
            .set_theme(theme_preference(&lock(&shared).settings.theme));
        let window = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => 0,
        };
        let overlay = overlay::spawn(shared.clone(), cc.egui_ctx.clone(), window);
        let current = lock(&shared).settings.current().clone();
        Self {
            shared,
            overlay,
            window,
            // `--page=designer|profiles|settings` opens straight to that page.
            page: match std::env::args()
                .find_map(|a| a.strip_prefix("--page=").map(str::to_owned))
                .as_deref()
            {
                Some("designer") => Page::Designer,
                Some("profiles") => Page::Profiles,
                Some("settings") => Page::Settings,
                _ => Page::Home,
            },
            history: History {
                committed: current,
                ..Default::default()
            },
            designer: designer::State::default(),
            profiles: profiles::State::default(),
            settings: settings::State::default(),
            message: String::new(),
            hide_frames: if start_hidden { 5 } else { 0 },
            page_shown: Page::Home,
            page_started: 0.0,
        }
    }

    fn select(&mut self, index: usize) {
        {
            let mut state = lock(&self.shared);
            state.settings.selected = index.min(state.settings.profiles.len() - 1);
            state.dirty = true;
        }
        self.history.stale = true;
        self.overlay.refresh();
    }

    fn set_current(&mut self, profile: Profile) {
        {
            let mut state = lock(&self.shared);
            let i = state.settings.selected;
            state.settings.profiles[i] = profile;
            state.dirty = true;
        }
        self.overlay.refresh();
    }

    fn current(&self) -> Profile {
        lock(&self.shared).settings.current().clone()
    }

    fn undo(&mut self) {
        let Some(previous) = self.history.undo.pop() else {
            return;
        };
        let now = self.current();
        self.history.redo.push(now);
        self.history.committed = previous.clone();
        self.set_current(previous);
    }

    fn redo(&mut self) {
        let Some(next) = self.history.redo.pop() else {
            return;
        };
        let now = self.current();
        self.history.undo.push(now);
        self.history.committed = next.clone();
        self.set_current(next);
    }

    /// Records finished edits. While a mouse button is held (a drag) nothing is recorded,
    /// so one drag is one undo step.
    fn track_history(&mut self, ui: &egui::Ui) {
        let (current, index) = {
            let state = lock(&self.shared);
            (state.settings.current().clone(), state.settings.selected)
        };
        let history = &mut self.history;
        if history.stale || history.index != index {
            *history = History {
                index,
                committed: current,
                ..Default::default()
            };
        } else if current != history.committed && !ui.input(|i| i.pointer.any_down()) {
            let before = std::mem::replace(&mut history.committed, current);
            history.undo.push(before);
            history.redo.clear();
            if history.undo.len() > MAX_HISTORY {
                history.undo.remove(0);
            }
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let colors = pal(ui);
        let frame = egui::Frame::new()
            .fill(colors.background)
            .inner_margin(egui::Margin {
                left: 20,
                right: 20,
                top: 14,
                bottom: 8,
            });
        egui::Panel::top("top")
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("RTCL")
                            .font(display_font(22.0))
                            .color(colors.ink),
                    );
                    ui.add_space(14.0);
                    for (page, label) in [
                        (Page::Home, "Home"),
                        (Page::Designer, "Designer"),
                        (Page::Profiles, "Profiles"),
                        (Page::Settings, "Settings"),
                    ] {
                        let on = self.page == page;
                        // The highlight and text colour fade between tabs.
                        let k = ui.ctx().animate_bool_with_time(
                            ui.scope_id().with(("tab", label)),
                            on,
                            0.16,
                        );
                        let text =
                            RichText::new(label).color(colors.muted.lerp_to_gamma(colors.ink, k));
                        let fill = Color32::TRANSPARENT.lerp_to_gamma(colors.surface, k);
                        let button = egui::Button::new(text).corner_radius(PILL).fill(fill);
                        if ui.add(button).clicked() {
                            self.page = page;
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (hidden, names, mut selected) = {
                            let state = lock(&self.shared);
                            let names: Vec<String> = state
                                .settings
                                .profiles
                                .iter()
                                .map(|p| p.name.clone())
                                .collect();
                            (state.settings.hidden, names, state.settings.selected)
                        };
                        let label = if hidden {
                            "Show crosshair"
                        } else {
                            "Hide crosshair"
                        };
                        if ui.add(primary(ui, label)).clicked() {
                            self.overlay.toggle();
                        }
                        let before = selected;
                        egui::ComboBox::from_id_salt("quick-profile")
                            .width(170.0)
                            .show_index(ui, &mut selected, names.len(), |i| names[i].clone());
                        if selected != before {
                            self.select(selected);
                        }
                    });
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Closing hides to the tray. Quit lives in Settings and the tray menu.
        if ui.ctx().input(|i| i.viewport().close_requested()) && self.window != 0 {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // SAFETY: our own window handle.
            unsafe { ShowWindow(self.window as HWND, SW_HIDE) };
        }
        // eframe shows the window after its first frame even if it was created hidden,
        // so a hidden start hides it again for the first few frames.
        if self.hide_frames > 0 && self.window != 0 {
            self.hide_frames -= 1;
            // SAFETY: our own window handle.
            unsafe { ShowWindow(self.window as HWND, SW_HIDE) };
            ui.ctx().request_repaint();
        }

        self.top_bar(ui);
        // Each page fades in and rises a few pixels. The same easing runs at launch.
        let now = ui.input(|i| i.time);
        if self.page != self.page_shown {
            self.page_shown = self.page;
            self.page_started = now;
        }
        let progress = ((now - self.page_started) / 0.22).clamp(0.0, 1.0) as f32;
        let eased = 1.0 - (1.0 - progress).powi(3);
        if progress < 1.0 {
            ui.ctx().request_repaint();
        }
        let original = self.current();
        let mut profile = original.clone();
        let mut action = None;
        let page_frame = egui::Frame::new()
            .fill(pal(ui).background)
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 4,
                bottom: 16,
            });
        egui::CentralPanel::default()
            .frame(page_frame)
            .show(ui, |ui| {
                ui.set_opacity(eased);
                ui.add_space((1.0 - eased) * 14.0);
                match self.page {
                    Page::Home => self.home_page(ui),
                    Page::Designer => action = self.designer_page(ui, &mut profile),
                    Page::Profiles => self.profiles_page(ui),
                    Page::Settings => self.settings_page(ui),
                }
            });

        if profile != original {
            self.set_current(profile);
        }
        match action {
            Some(Action::Undo) => self.undo(),
            Some(Action::Redo) => self.redo(),
            None => {}
        }
        self.track_history(ui);
    }

    fn on_exit(&mut self) {
        lock(&self.shared).settings.save();
    }
}
