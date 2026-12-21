//! The home page: the current crosshair, its status, and a shortcut to every profile.

use eframe::egui::{self, Align2, Sense, Stroke, vec2};

use super::profiles::draw_thumb;
use super::widgets::{card, display_font, heading, pal, pill, primary};
use super::{App, Page};
use crate::{lock, overlay, startup};

const MAX_LISTED: usize = 8;

impl App {
    pub(super) fn home_page(&mut self, ui: &mut egui::Ui) {
        let (profiles, selected, settings_view, exclusive) = {
            let state = lock(&self.shared);
            let settings = &state.settings;
            (
                settings.profiles.clone(),
                settings.selected,
                (
                    settings.hidden,
                    settings.toggle_key,
                    settings.next_key,
                    settings.prev_key,
                    state.hotkey_ok,
                    settings.monitor.clone(),
                ),
                state.exclusive_fullscreen,
            )
        };
        let (hidden, toggle_key, next_key, prev_key, hotkey_ok, device) = settings_view;
        self.refresh_thumbs(ui.ctx(), &profiles);
        let colors = pal(ui);

        let side = egui::Frame::new().inner_margin(egui::Margin {
            left: 16,
            ..Default::default()
        });
        egui::Panel::right("home-side")
            .exact_size(340.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(side)
            .show(ui, |ui| {
                card(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.profile_list(ui, &profiles, selected));
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                card(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new("Home")
                                    .font(display_font(24.0))
                                    .color(colors.ink),
                            );
                            ui.add_space(12.0);
                            if exclusive {
                                egui::Frame::new()
                                    .stroke(Stroke::new(1.0, colors.danger))
                                    .corner_radius(10)
                                    .inner_margin(10)
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(
                                                "A game is in exclusive fullscreen. Windows hides overlays there.",
                                            )
                                            .color(colors.danger),
                                        );
                                        ui.weak(
                                            "Set the game's display mode to Borderless, Windowed Fullscreen or Windowed, then the crosshair shows again.",
                                        );
                                    });
                                ui.add_space(10.0);
                            }

                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 250.0),
                                Sense::hover(),
                            );
                            let painter = ui.painter_at(rect);
                            draw_thumb(&painter, rect, 16, self.thumb(selected));
                            if hidden {
                                painter.text(
                                    rect.left_top() + vec2(16.0, 14.0),
                                    Align2::LEFT_TOP,
                                    "Hidden",
                                    egui::FontId::proportional(14.0),
                                    egui::Color32::WHITE,
                                );
                            }

                            ui.add_space(10.0);
                            ui.label(
                                egui::RichText::new(&profiles[selected].name)
                                    .font(display_font(20.0))
                                    .color(colors.ink),
                            );
                            ui.horizontal(|ui| {
                                if ui.add(primary(ui, "Edit in Designer")).clicked() {
                                    self.page = Page::Designer;
                                }
                                let label = if hidden {
                                    "Show crosshair"
                                } else {
                                    "Hide crosshair"
                                };
                                if ui.add(pill(label)).clicked() {
                                    self.overlay.toggle();
                                }
                            });

                            heading(ui, "Status");
                            let monitors = overlay::monitors();
                            let screen = overlay::pick(&monitors, &device).map_or_else(
                                || "unknown".to_owned(),
                                |m| {
                                    format!(
                                        "{} x {}",
                                        m.rect.right - m.rect.left,
                                        m.rect.bottom - m.rect.top
                                    )
                                },
                            );
                            let startup_on = startup::is_enabled();
                            ui.add_space(4.0);
                            // A grid keeps every value in one column.
                            egui::Grid::new("home-status")
                                .num_columns(2)
                                .spacing(vec2(32.0, 8.0))
                                .show(ui, |ui| {
                                    let rows = [
                                        (
                                            "Crosshair",
                                            if hidden { "Hidden" } else { "Showing" }.to_owned(),
                                            true,
                                        ),
                                        ("Screen", screen, true),
                                        ("Show or hide", toggle_key.label(), hotkey_ok[0]),
                                        ("Next profile", next_key.label(), hotkey_ok[1]),
                                        ("Previous profile", prev_key.label(), hotkey_ok[2]),
                                        (
                                            "Starts with Windows",
                                            if startup_on { "Yes" } else { "No" }.to_owned(),
                                            true,
                                        ),
                                    ];
                                    for (label, value, ok) in rows {
                                        ui.weak(label);
                                        let color = if ok { colors.ink } else { colors.danger };
                                        ui.label(egui::RichText::new(value).color(color));
                                        ui.end_row();
                                    }
                                });
                            if !hotkey_ok.iter().all(|ok| *ok) {
                                ui.label(
                                    egui::RichText::new(
                                        "A hotkey is taken by another app. Change it in Settings, where RTCL suggests a free one.",
                                    )
                                    .color(colors.danger),
                                );
                            }
                        });
                });
            });
    }

    fn profile_list(
        &mut self,
        ui: &mut egui::Ui,
        profiles: &[crate::profile::Profile],
        selected: usize,
    ) {
        let colors = pal(ui);
        ui.label(
            egui::RichText::new("Your profiles")
                .font(display_font(20.0))
                .color(colors.ink),
        );
        ui.add_space(8.0);
        let mut picked = None;
        for (i, profile) in profiles.iter().enumerate().take(MAX_LISTED) {
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
            let painter = ui.painter_at(rect);
            let hover = ui.ctx().animate_bool_with_time(
                response.id.with("hover"),
                response.hovered(),
                0.12,
            );
            let fill = colors.surface.lerp_to_gamma(colors.surface_hover, hover);
            let stroke = if i == selected {
                Stroke::new(2.0, colors.accent)
            } else {
                Stroke::NONE
            };
            painter.rect(rect, 14.0, fill, stroke, egui::StrokeKind::Inside);
            let thumb = egui::Rect::from_min_size(rect.min + vec2(7.0, 7.0), vec2(40.0, 40.0));
            draw_thumb(&painter.with_clip_rect(thumb), thumb, 8, self.thumb(i));
            painter.text(
                rect.left_center() + vec2(58.0, 0.0),
                Align2::LEFT_CENTER,
                &profile.name,
                egui::FontId::proportional(14.0),
                colors.ink,
            );
            if response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                picked = Some(i);
            }
        }
        if profiles.len() > MAX_LISTED {
            ui.weak(format!("and {} more", profiles.len() - MAX_LISTED));
        }
        if let Some(i) = picked {
            self.select(i);
        }
        ui.add_space(8.0);
        if ui.add(pill("Manage profiles")).clicked() {
            self.page = Page::Profiles;
        }

        ui.add_space(16.0);
        ui.weak("Overlays need borderless or windowed mode. Exclusive fullscreen hides them.");
    }
}
