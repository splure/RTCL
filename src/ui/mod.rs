//! The settings window: a top bar with five pages.

mod behavior;
mod designer;
mod home;
mod profiles;
mod settings;
mod widgets;

use eframe::egui::{self, Align, Color32, Layout, RichText, Stroke};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, ShowWindow};

use crate::overlay::{self, Overlay};
use crate::profile::Profile;
use crate::{Shared, lock};
use widgets::{display_font, pal, primary};

const MAX_HISTORY: usize = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Caption {
    Minimize,
    Maximize,
    Close,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Designer,
    Profiles,
    Behavior,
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

/// The app icon, also embedded in the exe by build.rs.
fn window_icon() -> egui::IconData {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../../assets/icon.png"
    )));
    let mut reader = decoder.read_info().expect("icon.png is valid");
    let mut rgba = vec![0; reader.output_buffer_size().expect("icon size")];
    let info = reader.next_frame(&mut rgba).expect("icon.png decodes");
    egui::IconData {
        rgba,
        width: info.width,
        height: info.height,
    }
}

pub fn run(shared: Shared, start_hidden: bool) -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([980.0, 700.0])
        .with_min_inner_size([860.0, 580.0])
        .with_decorations(false)
        .with_icon(window_icon());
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
    /// +1 when the last tab switch moved right, -1 when left.
    page_dir: f32,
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
                Some("behavior") => Page::Behavior,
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
            page_dir: 1.0,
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
            if state.settings.profiles[i].shortcut != profile.shortcut {
                self.overlay.reload_hotkeys();
            }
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

    /// Dot matrix and drifting snow behind everything.
    fn backdrop(&self, ui: &egui::Ui) {
        let colors = pal(ui);
        let rect = ui.max_rect();
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, colors.background);
        let dot = colors.ink.gamma_multiply(0.15);
        let step = 22.0;
        let mut y = rect.top() + 11.0;
        while y < rect.bottom() {
            // Fades towards the bottom of the window.
            let fade = (1.0 - (y - rect.top()) / rect.height() * 0.75).max(0.0);
            let mut x = rect.left() + 11.0;
            while x < rect.right() {
                painter.circle_filled(egui::pos2(x, y), 1.0, dot.gamma_multiply(fade));
                x += step;
            }
            y += step;
        }
        let t = ui.input(|i| i.time) as f32;
        for i in 0..64u32 {
            let h = |salt: u32| {
                let v = (i + 1)
                    .wrapping_mul(2_654_435_761)
                    .wrapping_add(salt.wrapping_mul(40_503));
                ((v ^ (v >> 15)).wrapping_mul(2_246_822_519) >> 8) as f32 / 16_777_216.0
            };
            let speed = 14.0 + h(1) * 26.0;
            let size = 1.2 + h(2) * 2.2;
            let travel = rect.height() + 24.0;
            let y = rect.top() - 12.0 + (t * speed + h(3) * travel) % travel;
            let x = rect.left()
                + h(4) * rect.width()
                + (t * 0.7 + h(5) * std::f32::consts::TAU).sin() * 14.0;
            let color = colors.ink.gamma_multiply(0.2 + h(6) * 0.4);
            let c = egui::pos2(x, y);
            if size > 2.2 {
                // A small six-armed flake.
                let stroke = Stroke::new(1.0, color);
                for k in 0..3 {
                    let a = k as f32 * std::f32::consts::PI / 3.0 + t * 0.2;
                    let d = egui::vec2(a.cos(), a.sin()) * size;
                    painter.line_segment([c - d, c + d], stroke);
                }
            } else {
                painter.circle_filled(c, size * 0.6, color);
            }
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let colors = pal(ui);
        egui::Panel::top("title")
            .show_separator_line(false)
            .exact_size(34.0)
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                let rect = ui.max_rect();
                let drag = ui.interact(
                    rect,
                    ui.scope_id().with("drag"),
                    egui::Sense::click_and_drag(),
                );
                if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
                if drag.double_clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                let painter = ui.painter();
                painter.text(
                    rect.left_center() + egui::vec2(16.0, 0.0),
                    egui::Align2::LEFT_CENTER,
                    "RTCL",
                    display_font(15.0),
                    colors.ink,
                );
                // Window buttons, drawn by hand so they match the theme.
                let size = egui::vec2(46.0, rect.height());
                for (n, kind) in [Caption::Minimize, Caption::Maximize, Caption::Close]
                    .into_iter()
                    .rev()
                    .enumerate()
                {
                    let r = egui::Rect::from_min_size(
                        egui::pos2(rect.right() - size.x * (n as f32 + 1.0), rect.top()),
                        size,
                    );
                    let response =
                        ui.interact(r, ui.scope_id().with(("cap", n)), egui::Sense::click());
                    let hover = ui.ctx().animate_bool_with_time(
                        response.id.with("h"),
                        response.hovered(),
                        0.12,
                    );
                    let fill = if kind == Caption::Close {
                        colors.danger
                    } else {
                        colors.surface_hover
                    };
                    painter.rect_filled(r, 0.0, fill.gamma_multiply(hover));
                    let ink = if kind == Caption::Close && hover > 0.5 {
                        Color32::WHITE
                    } else {
                        colors.ink
                    };
                    let s = Stroke::new(1.2, ink);
                    let c = r.center();
                    match kind {
                        Caption::Minimize => {
                            painter.line_segment(
                                [c + egui::vec2(-5.0, 0.0), c + egui::vec2(5.0, 0.0)],
                                s,
                            );
                        }
                        Caption::Maximize => {
                            painter.rect_stroke(
                                egui::Rect::from_center_size(c, egui::Vec2::splat(10.0)),
                                1.0,
                                s,
                                egui::StrokeKind::Inside,
                            );
                        }
                        Caption::Close => {
                            for d in [egui::vec2(5.0, 5.0), egui::vec2(5.0, -5.0)] {
                                painter.line_segment([c - d, c + d], s);
                            }
                        }
                    }
                    if response.clicked() {
                        let cmd = match kind {
                            Caption::Minimize => egui::ViewportCommand::Minimized(true),
                            Caption::Maximize => egui::ViewportCommand::Maximized(!maximized),
                            // Close is turned into hide-to-tray in `ui`.
                            Caption::Close => egui::ViewportCommand::Close,
                        };
                        ui.ctx().send_viewport_cmd(cmd);
                    }
                }
            });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let colors = pal(ui);
        let frame = egui::Frame::new()
            .fill(Color32::TRANSPARENT)
            .inner_margin(egui::Margin {
                left: 16,
                right: 16,
                top: 4,
                bottom: 8,
            });
        egui::Panel::top("top")
            .show_separator_line(false)
            .frame(frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Centre the tab group on the window.
                    let wanted =
                        (ui.max_rect().center().x - 191.0).min(ui.max_rect().right() - 680.);
                    ui.add_space((wanted - ui.cursor().left()).max(12.0));
                    egui::Frame::new()
                        .fill(colors.card)
                        .stroke(egui::Stroke::new(1.0, colors.line))
                        .corner_radius(8)
                        .inner_margin(3)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            for (page, label) in [
                                (Page::Home, "Home"),
                                (Page::Designer, "Designer"),
                                (Page::Profiles, "Profiles"),
                                (Page::Behavior, "Behavior"),
                                (Page::Settings, "Settings"),
                            ] {
                                let on = self.page == page;
                                // The highlight and text colour fade between tabs.
                                let k = ui.ctx().animate_bool_with_time(
                                    ui.scope_id().with(("tab", label)),
                                    on,
                                    0.16,
                                );
                                let text = RichText::new(label)
                                    .color(colors.muted.lerp_to_gamma(colors.ink, k));
                                let fill =
                                    Color32::TRANSPARENT.lerp_to_gamma(colors.surface_hover, k);
                                let button = egui::Button::new(text)
                                    .corner_radius(6)
                                    .fill(fill)
                                    .stroke(egui::Stroke::NONE);
                                if ui.add(button).clicked() {
                                    self.page = page;
                                }
                            }
                        });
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
                            .width(150.0)
                            .selected_text(&names[selected])
                            .show_ui(ui, |ui| {
                                let profiles = lock(&self.shared).settings.profiles.clone();
                                self.refresh_thumbs(ui.ctx(), &profiles);
                                for (i, p) in profiles.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let (rect, response) = ui.allocate_exact_size(
                                            egui::vec2(38., 38.),
                                            egui::Sense::click(),
                                        );
                                        profiles::draw_thumb(ui.painter(), rect, 4, self.thumb(i));
                                        let label = if p.favorite {
                                            format!("* {}", p.name)
                                        } else {
                                            p.name.clone()
                                        };
                                        if ui.selectable_label(i == selected, label).clicked()
                                            || response.clicked()
                                        {
                                            selected = i;
                                            ui.close();
                                        }
                                    });
                                }
                            });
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

        self.backdrop(ui);
        self.title_bar(ui);
        self.top_bar(ui);
        if let Some(error) = lock(&self.shared).save_error.clone() {
            egui::Panel::bottom("save-error").show(ui, |ui| {
                ui.colored_label(
                    Color32::LIGHT_RED,
                    format!("Settings not saved. Retrying automatically. {error}"),
                );
            });
        }
        // Keep the snow moving, but not while hidden in the tray.
        // SAFETY: our own window handle.
        if self.window != 0 && unsafe { IsWindowVisible(self.window as HWND) } != 0 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(33));
        }
        // Each page fades in and rises a few pixels. The same easing runs at launch.
        let now = ui.input(|i| i.time);
        if self.page != self.page_shown {
            self.page_dir = if self.page as usize >= self.page_shown as usize {
                1.0
            } else {
                -1.0
            };
            self.page_shown = self.page;
            self.page_started = now;
        }
        let progress = ((now - self.page_started) / 0.5).clamp(0.0, 1.0) as f32;
        // Ease-out quint: a fast start that settles softly.
        let eased = 1.0 - (1.0 - progress).powi(5);
        if progress < 1.0 {
            ui.ctx().request_repaint();
        }
        let (index, original) = {
            let st = lock(&self.shared);
            (st.settings.selected, st.settings.current().clone())
        };
        let mut profile = original.clone();
        let mut action = None;
        let page_frame = egui::Frame::new()
            .fill(Color32::TRANSPARENT)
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
                // The page slides in from the side the tab sits on.
                let shifted = ui
                    .max_rect()
                    .translate(egui::vec2(self.page_dir * 48.0 * (1.0 - eased), 0.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(shifted), |ui| {
                    match self.page {
                        Page::Home => self.home_page(ui),
                        Page::Designer => action = self.designer_page(ui, &mut profile),
                        Page::Profiles => self.profiles_page(ui),
                        Page::Behavior => self.behavior_page(ui, &mut profile),
                        Page::Settings => self.settings_page(ui),
                    }
                });
            });

        if profile != original {
            let mut st = lock(&self.shared);
            if let Some(p) = st.settings.profiles.get_mut(index)
                && *p == original
            {
                if p.shortcut != profile.shortcut {
                    self.overlay.reload_hotkeys();
                }
                *p = profile;
                st.dirty = true;
                drop(st);
                self.overlay.refresh();
            }
        }
        match action {
            Some(Action::Undo) => self.undo(),
            Some(Action::Redo) => self.redo(),
            None => {}
        }
        self.track_history(ui);
    }

    fn on_exit(&mut self) {
        crate::persist(&self.shared, true);
    }
}
