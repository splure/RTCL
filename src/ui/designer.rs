//! The designer page: a big zoomable canvas for shapes, and a pixel painter.

use std::collections::HashMap;

use eframe::egui::{self, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, vec2};

use super::widgets::{Pal, card, check, color_picker, heading, pal, pill, segmented, slider};
use super::{Action, App};
use crate::profile::{MAX_LAYERS, PIXEL_SIZES, Profile, import_image};
use crate::render::{self, Image, rasterize_to_grid};
use crate::shapes::{DOT_STYLES, LINE_STYLES, LineStyle, line_style};

#[derive(Clone, Copy, PartialEq)]
enum Bg {
    Dark,
    Light,
    Grass,
    Sky,
    Brick,
    Shot,
}

const BACKGROUNDS: [(&str, Bg); 6] = [
    ("Dark", Bg::Dark),
    ("Light", Bg::Light),
    ("Grass", Bg::Grass),
    ("Sky", Bg::Sky),
    ("Brick", Bg::Brick),
    ("Screenshot", Bg::Shot),
];

impl Bg {
    fn color(self) -> Color32 {
        match self {
            Bg::Dark | Bg::Shot => Color32::from_rgb(28, 28, 30),
            Bg::Light => Color32::from_rgb(242, 242, 247),
            Bg::Grass => Color32::from_rgb(74, 107, 58),
            Bg::Sky => Color32::from_rgb(122, 167, 214),
            Bg::Brick => Color32::from_rgb(138, 75, 56),
        }
    }

    fn is_light(self) -> bool {
        matches!(self, Bg::Light | Bg::Sky)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Lines,
    Dot,
    Outline,
    Draw,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Lines, "Lines"),
    (Tab::Dot, "Center dot"),
    (Tab::Outline, "Outline"),
    (Tab::Draw, "Draw"),
];

pub struct State {
    /// The shape tab last opened; the Draw tab follows the profile's pixel mode.
    tab: Tab,
    /// Small rendered pictures for the tabs and style tiles.
    icons: HashMap<String, (Profile, egui::TextureHandle)>,
    zoom: f32,
    grid: bool,
    bg: Bg,
    shot: Option<egui::TextureHandle>,
    paint: Color32,
    mirror_x: bool,
    mirror_y: bool,
    texture: Option<(Profile, egui::TextureHandle)>,
    last_cell: Option<(i32, i32)>,
    /// The layer being edited: 0 is the base crosshair, n is `layers[n - 1]`.
    layer: usize,
    merge_error: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: Tab::Lines,
            icons: HashMap::new(),
            zoom: 10.0,
            grid: true,
            bg: Bg::Dark,
            shot: None,
            paint: Color32::from_rgb(0, 255, 102),
            mirror_x: true,
            mirror_y: true,
            texture: None,
            last_cell: None,
            layer: 0,
            merge_error: false,
        }
    }
}

impl App {
    pub(super) fn designer_page(
        &mut self,
        ui: &mut egui::Ui,
        profile: &mut Profile,
    ) -> Option<Action> {
        let mut action = None;
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z))
            || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Y))
        {
            action = Some(Action::Redo);
        } else if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Z)) {
            action = Some(Action::Undo);
        }
        let (can_undo, can_redo) = (!self.history.undo.is_empty(), !self.history.redo.is_empty());
        let state = &mut self.designer;
        state.layer = state.layer.min(profile.layers.len());

        egui::Panel::top("designer-tabs")
            .show_separator_line(false)
            .frame(egui::Frame::new().inner_margin(egui::Margin {
                bottom: 12,
                ..Default::default()
            }))
            .show(ui, |ui| {
                layer_bar(state, ui, profile);
                let target = layer_mut(profile, state.layer);
                ui.horizontal_wrapped(|ui| {
                    if state.layer > 0 {
                        ui.add(
                            egui::TextEdit::singleline(&mut target.name)
                                .desired_width(100.)
                                .char_limit(24),
                        );
                    }
                    check(ui, &mut target.disabled, "Hidden");
                    check(ui, &mut target.locked, "Lock design");
                    check(ui, &mut target.expand, "Expand on fire");
                    if target.expand {
                        ui.add(
                            egui::DragValue::new(&mut target.spread_percent)
                                .range(0..=200)
                                .suffix("%"),
                        )
                        .on_hover_text("Share of the global firing gap");
                    }
                    egui::ComboBox::from_id_salt("condition")
                        .selected_text(if target.condition.is_empty() {
                            "Always"
                        } else {
                            target.condition.as_str()
                        })
                        .show_ui(ui, |ui| {
                            for (key, label) in [
                                ("", "Always"),
                                ("Aim", "Aim"),
                                ("Hip", "Hip"),
                                ("Fire", "Fire"),
                            ] {
                                ui.selectable_value(&mut target.condition, key.into(), label);
                            }
                        });
                });
                ui.add_space(8.0);
                let layer = state.layer;
                ui.add_enabled_ui(!layer_mut(profile, layer).locked, |ui| {
                    tab_bar(state, ui, layer_mut(profile, layer))
                });
            });
        let layer = state.layer;

        let side = egui::Frame::new().inner_margin(egui::Margin {
            left: 16,
            ..Default::default()
        });
        egui::Panel::right("designer-controls")
            .exact_size(352.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(side)
            .show(ui, |ui| {
                card(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            let profile = layer_mut(profile, layer);
                            if profile.locked {
                                ui.weak("Unlock this layer to edit its design.");
                                return;
                            }
                            if profile.pixel_mode {
                                pixel_controls(state, ui, profile, layer > 0);
                                return;
                            }
                            match state.tab {
                                Tab::Dot => dot_controls(state, ui, profile),
                                Tab::Outline => outline_controls(ui, profile),
                                Tab::Lines | Tab::Draw => line_controls(state, ui, profile),
                            }
                            position_controls(ui, profile, layer > 0);
                            ui.add_space(8.0);
                        });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                card(ui, |ui| {
                    let target = layer_mut(profile, layer);
                    let locked = target.locked;
                    let original = locked.then(|| target.clone());
                    if let Some(next) = toolbar(state, ui, target, can_undo, can_redo) {
                        action = Some(next);
                    }
                    ui.add_space(6.0);
                    canvas(state, ui, profile, layer);
                    if let Some(original) = original {
                        *layer_mut(profile, layer) = original;
                    }
                });
            });
        action
    }
}

fn toolbar(
    state: &mut State,
    ui: &mut egui::Ui,
    profile: &mut Profile,
    can_undo: bool,
    can_redo: bool,
) -> Option<Action> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        if ui.add_enabled(can_undo, pill("Undo")).clicked() {
            action = Some(Action::Undo);
        }
        if ui.add_enabled(can_redo, pill("Redo")).clicked() {
            action = Some(Action::Redo);
        }
    });
    ui.horizontal_wrapped(|ui| {
        if !profile.pixel_mode {
            ui.label("Zoom");
            ui.spacing_mut().slider_width = 110.0;
            ui.add(egui::Slider::new(&mut state.zoom, 2.0..=16.0).show_value(false));
            check(ui, &mut state.grid, "Grid");
            ui.add_space(8.0);
        }
        ui.label("Background");
        let mut bg = state.bg;
        let shown = BACKGROUNDS
            .iter()
            .find(|(_, value)| *value == bg)
            .map_or("Dark", |(label, _)| *label);
        egui::ComboBox::from_id_salt("designer-background")
            .selected_text(shown)
            .width(130.0)
            .show_ui(ui, |ui| {
                for (label, value) in BACKGROUNDS {
                    ui.selectable_value(&mut bg, value, label);
                }
            });
        if bg != state.bg {
            if bg == Bg::Shot {
                // Keep the old background if no screenshot is chosen.
                if let Some(texture) = pick_screenshot(ui.ctx()) {
                    state.shot = Some(texture);
                    state.bg = bg;
                }
            } else {
                state.bg = bg;
            }
        }
    });
    action
}

fn pick_screenshot(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let path = rfd::FileDialog::new()
        .add_filter("PNG images", &["png"])
        .pick_file()?;
    let image = Image::load(&path.to_string_lossy())?;
    let (width, height, rgba) = image.parts();
    let color = egui::ColorImage::from_rgba_unmultiplied([width, height], rgba);
    Some(ctx.load_texture("screenshot", color, egui::TextureOptions::LINEAR))
}

/// The profile itself for layer 0, otherwise one of its extra layers.
fn layer_mut(profile: &mut Profile, layer: usize) -> &mut Profile {
    if layer == 0 || layer > profile.layers.len() {
        profile
    } else {
        &mut profile.layers[layer - 1]
    }
}

/// Picks the layer to edit, and adds or removes layers.
fn layer_bar(state: &mut State, ui: &mut egui::Ui, p: &mut Profile) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Layers");
        for i in 0..=p.layers.len() {
            let name = if i == 0 {
                "Base".to_owned()
            } else {
                format!(
                    "{} {}",
                    i,
                    p.layers[i - 1].name.chars().take(12).collect::<String>()
                )
            };
            let response = ui
                .push_id(i, |ui| {
                    ui.add(
                        pill(&name)
                            .selected(state.layer == i)
                            .sense(Sense::click_and_drag()),
                    )
                })
                .inner;
            if response.clicked() {
                state.layer = i;
            }
            if i > 0 {
                response.dnd_set_drag_payload(i);
                if let Some(from) = response.dnd_release_payload::<usize>()
                    && *from > 0
                    && *from <= p.layers.len()
                {
                    let layer = p.layers.remove(*from - 1);
                    p.layers.insert(i - 1, layer);
                    state.layer = i;
                }
            }
        }
        if p.layers.len() < MAX_LAYERS && ui.add(pill("Add layer")).clicked() {
            p.layers.push(Profile {
                name: "Layer".into(),
                cross: false,
                dot: true,
                color: "#FFFFFF".into(),
                ..Default::default()
            });
            state.layer = p.layers.len();
        }
        if state.layer > 0 {
            let i = state.layer - 1;
            if i > 0 && ui.button("Lower").clicked() {
                p.layers.swap(i, i - 1);
                state.layer -= 1;
            }
            if i + 1 < p.layers.len() && ui.button("Raise").clicked() {
                p.layers.swap(i, i + 1);
                state.layer += 1;
            }
            if p.layers.len() < MAX_LAYERS && ui.button("Duplicate").clicked() {
                let mut copy = p.layers[i].clone();
                copy.name.push_str(" copy");
                copy.locked = false;
                p.layers.insert(i + 1, copy);
                state.layer += 1;
            }
        }
        if !p.layers.is_empty()
            && std::iter::once(&*p)
                .chain(&p.layers)
                .all(|l| !l.locked && !l.disabled && l.condition.is_empty())
            && ui
                .button("Merge visible")
                .on_hover_text("Flatten all layers to a static PNG. Undo restores the layers.")
                .clicked()
        {
            state.merge_error = merge(p).is_none();
            if !state.merge_error {
                state.layer = 0;
            }
        }
        if state.merge_error {
            ui.weak("Could not save PNG. Merged size must be 8 to 400 px.");
        }
        if state.layer > 0
            && !p.layers[state.layer - 1].locked
            && ui.add(pill("Remove this layer")).clicked()
        {
            p.layers.remove(state.layer - 1);
            state.layer -= 1;
        }
    });
}

fn canvas(state: &mut State, ui: &mut egui::Ui, whole: &mut Profile, layer: usize) {
    let colors = pal(ui);
    let hint_height = 24.0;
    let size = vec2(
        ui.available_width(),
        (ui.available_height() - hint_height).max(120.0),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    paint_background(state, &painter, rect);

    if layer_mut(whole, layer).pixel_mode {
        pixel_canvas(state, ui, &response, rect, layer_mut(whole, layer), colors);
        ui.weak("Left-drag paints, right-drag erases. Ctrl+Z undoes.");
    } else {
        shape_canvas(state, ui, rect, whole);
        ui.weak("Ctrl+Z undoes.");
    }
}

fn paint_background(state: &State, painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, 14.0, state.bg.color());
    if state.bg == Bg::Shot
        && let Some(texture) = &state.shot
    {
        // "Cover" fit: fill the canvas and crop the overflow.
        let tex = texture.resolution_vec2();
        let scale = (rect.width() / tex.x).max(rect.height() / tex.y);
        let shown = vec2(rect.width() / scale / tex.x, rect.height() / scale / tex.y);
        let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), shown);
        painter.image(texture.id(), rect, uv, Color32::WHITE);
    }
}

fn grid_stroke(state: &State, alpha: u8) -> Stroke {
    let base = if state.bg.is_light() { 0 } else { 255 };
    Stroke::new(
        1.0,
        Color32::from_rgba_unmultiplied(base, base, base, alpha),
    )
}

fn shape_canvas(state: &mut State, ui: &mut egui::Ui, rect: Rect, profile: &Profile) {
    let painter = ui.painter_at(rect);
    let origin = rect.center();
    let zoom = state.zoom;

    if state
        .texture
        .as_ref()
        .is_none_or(|(shown, _)| shown != profile)
    {
        let bitmap = render::render(profile);
        let color = egui::ColorImage::from_rgba_premultiplied([bitmap.size; 2], &bitmap.pixels);
        let texture = ui
            .ctx()
            .load_texture("designer", color, egui::TextureOptions::NEAREST);
        state.texture = Some((profile.clone(), texture));
    }

    if state.grid && zoom >= 5.0 {
        let first = ((rect.left() - origin.x) / zoom).ceil() as i32;
        let last = ((rect.right() - origin.x) / zoom).floor() as i32;
        for k in first..=last {
            let x = origin.x + k as f32 * zoom;
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                grid_stroke(state, 16),
            );
        }
        let first = ((rect.top() - origin.y) / zoom).ceil() as i32;
        let last = ((rect.bottom() - origin.y) / zoom).floor() as i32;
        for k in first..=last {
            let y = origin.y + k as f32 * zoom;
            painter.line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                grid_stroke(state, 16),
            );
        }
    }
    // Axes through the screen centre.
    let axis = grid_stroke(state, 70);
    painter.line_segment(
        [
            Pos2::new(origin.x, rect.top()),
            Pos2::new(origin.x, rect.bottom()),
        ],
        axis,
    );
    painter.line_segment(
        [
            Pos2::new(rect.left(), origin.y),
            Pos2::new(rect.right(), origin.y),
        ],
        axis,
    );

    if let Some((_, texture)) = &state.texture {
        let shown = texture.resolution_vec2() * zoom;
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(
            texture.id(),
            Rect::from_center_size(origin, shown),
            uv,
            Color32::WHITE,
        );
    }
}

fn pixel_canvas(
    state: &mut State,
    ui: &mut egui::Ui,
    response: &egui::Response,
    rect: Rect,
    profile: &mut Profile,
    colors: Pal,
) {
    let painter = ui.painter_at(rect);
    let n = profile.pixel_size as usize;
    let cell = ((rect.width().min(rect.height()) - 24.0) / n as f32)
        .floor()
        .max(4.0);
    let side = cell * n as f32;
    let area = Rect::from_center_size(rect.center(), vec2(side, side));
    let mut pixels = profile.pixel_bytes().unwrap_or_else(|| vec![0; n * n * 4]);

    // Checker under the pixels, so empty and transparent cells are visible.
    let (light, dark) = (Color32::from_gray(70), Color32::from_gray(54));
    for y in 0..n {
        for x in 0..n {
            let at =
                Rect::from_min_size(area.min + vec2(x as f32, y as f32) * cell, vec2(cell, cell));
            painter.rect_filled(at, 0.0, if (x + y) % 2 == 0 { light } else { dark });
            let i = (y * n + x) * 4;
            if pixels[i + 3] > 0 {
                let c = Color32::from_rgba_unmultiplied(
                    pixels[i],
                    pixels[i + 1],
                    pixels[i + 2],
                    pixels[i + 3],
                );
                painter.rect_filled(at, 0.0, c);
            }
        }
    }
    let mid = Stroke::new(1.5, colors.accent);
    painter.line_segment(
        [
            Pos2::new(area.center().x, area.top()),
            Pos2::new(area.center().x, area.bottom()),
        ],
        mid,
    );
    painter.line_segment(
        [
            Pos2::new(area.left(), area.center().y),
            Pos2::new(area.right(), area.center().y),
        ],
        mid,
    );

    let mut changed = false;
    let down = response.is_pointer_button_down_on();
    let secondary = ui.input(|i| i.pointer.secondary_down());
    let hover = ui.input(|i| i.pointer.latest_pos());
    if down
        && let Some(pos) = hover
        && area.expand(1.0).contains(pos)
    {
        let cell_of = |p: Pos2| {
            let d = (p - area.min) / cell;
            (
                (d.x.floor() as i32).clamp(0, n as i32 - 1),
                (d.y.floor() as i32).clamp(0, n as i32 - 1),
            )
        };
        let target = cell_of(pos);
        let from = state.last_cell.unwrap_or(target);
        let color = if secondary {
            [0, 0, 0, 0]
        } else {
            state.paint.to_array()
        };
        let steps = (target.0 - from.0)
            .abs()
            .max((target.1 - from.1).abs())
            .max(1);
        for s in 0..=steps {
            let x = from.0 + (target.0 - from.0) * s / steps;
            let y = from.1 + (target.1 - from.1) * s / steps;
            changed |= put(&mut pixels, n, x, y, color, state.mirror_x, state.mirror_y);
        }
        state.last_cell = Some(target);
    } else {
        state.last_cell = None;
    }
    if changed {
        profile.set_pixel_bytes(&pixels);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
}

/// Sets one cell and its mirror images. Returns true if anything changed.
fn put(pixels: &mut [u8], n: usize, x: i32, y: i32, color: [u8; 4], mx: bool, my: bool) -> bool {
    let last = n as i32 - 1;
    let mut cells = vec![(x, y)];
    if mx {
        cells.push((last - x, y));
    }
    if my {
        cells.push((x, last - y));
    }
    if mx && my {
        cells.push((last - x, last - y));
    }
    let mut changed = false;
    for (cx, cy) in cells {
        let i = (cy as usize * n + cx as usize) * 4;
        if pixels[i..i + 4] != color {
            pixels[i..i + 4].copy_from_slice(&color);
            changed = true;
        }
    }
    changed
}

fn position_controls(ui: &mut egui::Ui, p: &mut Profile, is_layer: bool) {
    heading(
        ui,
        if is_layer {
            "Position (pixels from the base crosshair)"
        } else {
            "Position (pixels from center)"
        },
    );
    slider(ui, "Horizontal", &mut p.offset_x, -500..=500);
    slider(ui, "Vertical", &mut p.offset_y, -500..=500);
    ui.horizontal_wrapped(|ui| {
        for (label, dx, dy) in [
            ("Left", -1, 0),
            ("Right", 1, 0),
            ("Up", 0, -1),
            ("Down", 0, 1),
        ] {
            if ui.add(pill(label)).clicked() {
                p.offset_x = (p.offset_x + dx).clamp(-500, 500);
                p.offset_y = (p.offset_y + dy).clamp(-500, 500);
            }
        }
        if ui.add(pill("Center")).clicked() {
            p.offset_x = 0;
            p.offset_y = 0;
        }
    });
}

/// The crosshair drawn by `p`, cached under `key` and scaled to fit `area`.
fn icon(state: &mut State, ui: &egui::Ui, key: String, p: Profile, area: Rect) {
    if state.icons.get(&key).is_none_or(|(shown, _)| *shown != p) {
        let bitmap = render::render(&p);
        let color = egui::ColorImage::from_rgba_premultiplied([bitmap.size; 2], &bitmap.pixels);
        let texture = ui
            .ctx()
            .load_texture("icon", color, egui::TextureOptions::LINEAR);
        state.icons.insert(key.clone(), (p, texture));
    }
    let Some((_, texture)) = state.icons.get(&key) else {
        return;
    };
    let natural = texture.resolution_vec2();
    let zoom = (area.width() / natural.x).min(2.0);
    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let shown = Rect::from_center_size(area.center(), natural * zoom);
    ui.painter().image(texture.id(), shown, uv, Color32::WHITE);
}

fn tab_bar(state: &mut State, ui: &mut egui::Ui, p: &mut Profile) {
    let colors = pal(ui);
    // Tab pictures show the layer being edited on its own.
    let own = Profile {
        layers: Vec::new(),
        offset_x: 0,
        offset_y: 0,
        ..p.clone()
    };
    let current = if p.pixel_mode { Tab::Draw } else { state.tab };
    let gap = 8.0;
    ui.spacing_mut().item_spacing.x = gap;
    let width = (ui.available_width() - gap * 3.0) / 4.0;
    ui.horizontal(|ui| {
        for (tab, label) in TABS {
            let (rect, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
            let on = tab == current;
            let fill = if on || response.hovered() {
                colors.surface
            } else {
                colors.card
            };
            ui.painter().rect_filled(rect, 14.0, fill);
            if on {
                let line = Rect::from_min_size(
                    egui::pos2(rect.left() + 16.0, rect.bottom() - 3.0),
                    vec2(rect.width() - 32.0, 3.0),
                );
                ui.painter().rect_filled(line, 2.0, colors.accent);
            }
            let tile = Rect::from_min_size(rect.min + vec2(12.0, 10.0), vec2(36.0, 36.0));
            ui.painter()
                .rect_filled(tile, 8.0, Color32::from_rgb(40, 44, 51));
            let (preview, visible) = match tab {
                Tab::Lines => (
                    Profile {
                        dot: false,
                        circle: false,
                        pixel_mode: false,
                        ..own.clone()
                    },
                    p.cross,
                ),
                Tab::Dot => (
                    Profile {
                        cross: false,
                        circle: false,
                        dot: true,
                        pixel_mode: false,
                        ..own.clone()
                    },
                    p.dot,
                ),
                Tab::Outline => (
                    Profile {
                        pixel_mode: false,
                        ..own.clone()
                    },
                    p.outline,
                ),
                Tab::Draw => (
                    Profile {
                        pixel_mode: true,
                        ..own.clone()
                    },
                    p.pixel_bytes().is_some(),
                ),
            };
            icon(state, ui, format!("tab-{label}"), preview, tile.shrink(4.0));
            ui.painter().text(
                egui::pos2(tile.right() + 10.0, rect.center().y - 9.0),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(14.0),
                colors.ink,
            );
            let status = match (tab, visible) {
                (Tab::Draw, true) => "Painted",
                (Tab::Draw, false) => "Empty",
                (_, true) => "Visible",
                (_, false) => "Off",
            };
            ui.painter().text(
                egui::pos2(tile.right() + 10.0, rect.center().y + 10.0),
                egui::Align2::LEFT_CENTER,
                status,
                egui::FontId::proportional(12.0),
                colors.muted,
            );
            if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                p.pixel_mode = tab == Tab::Draw;
                if tab != Tab::Draw {
                    state.tab = tab;
                }
            }
        }
    });
}

/// A square button showing a rendered sample, outlined when selected.
fn style_tile(
    state: &mut State,
    ui: &mut egui::Ui,
    label: &str,
    on: bool,
    sample: Option<Profile>,
) -> bool {
    let colors = pal(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(68.0, 68.0), Sense::click());
    let fill = if response.hovered() {
        colors.surface_hover
    } else {
        colors.surface
    };
    let stroke = if on {
        Stroke::new(2.0, colors.accent)
    } else {
        Stroke::NONE
    };
    ui.painter()
        .rect(rect, 10.0, fill, stroke, egui::StrokeKind::Inside);
    let area = Rect::from_center_size(rect.center() - vec2(0.0, 8.0), vec2(38.0, 38.0));
    ui.painter()
        .rect_filled(area, 6.0, Color32::from_rgb(40, 44, 51));
    match sample {
        Some(sample) => icon(
            state,
            ui,
            format!("style-{label}"),
            sample,
            area.shrink(2.0),
        ),
        // Images have no sample: draw a little picture frame.
        None => {
            let frame = area.shrink2(vec2(8.0, 11.0));
            let white = Stroke::new(1.5, Color32::WHITE);
            ui.painter()
                .rect_stroke(frame, 2.0, white, egui::StrokeKind::Inside);
            ui.painter().line(
                vec![
                    frame.left_bottom() + vec2(3.0, -3.0),
                    frame.center(),
                    frame.right_bottom() + vec2(-3.0, -3.0),
                ],
                white,
            );
        }
    }
    ui.painter().text(
        egui::pos2(rect.center().x, rect.bottom() - 9.0),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(10.0),
        colors.ink,
    );
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn sample() -> Profile {
    Profile {
        color: "#FFFFFF".into(),
        outline: false,
        length: 6,
        thickness: 2,
        gap: 4,
        ..Default::default()
    }
}

fn line_controls(state: &mut State, ui: &mut egui::Ui, p: &mut Profile) {
    heading(ui, "Appearance");
    check(ui, &mut p.cross, "Show lines");
    let style = line_style(p);
    if style != LineStyle::Image {
        color_picker(ui, &mut p.color);
    }
    ui.add_space(4.0);
    egui::Grid::new("line-styles")
        .spacing(vec2(6.0, 6.0))
        .show(ui, |ui| {
            for (i, (value, name, label)) in LINE_STYLES.into_iter().enumerate() {
                let preview = (value != LineStyle::Image).then(|| {
                    let mut s = Profile {
                        line_style: name.into(),
                        ..sample()
                    };
                    if matches!(value, LineStyle::ChevronIn | LineStyle::ChevronOut) {
                        s.gap = 7;
                        s.length = 5;
                    }
                    if value == LineStyle::Text {
                        s.text = "A".into();
                        s.length = 8;
                    }
                    s
                });
                if style_tile(state, ui, label, value == style, preview) {
                    p.line_style = name.into();
                    p.t_style = false;
                    p.cross = true;
                }
                if i % 4 == 3 {
                    ui.end_row();
                }
            }
        });

    let style = line_style(p);
    let arms = !matches!(style, LineStyle::Text | LineStyle::Image);
    if arms {
        ui.horizontal(|ui| {
            ui.label("Arms");
            ui.add_space(62.0);
            if ui.add(pill("-")).clicked() {
                p.arms = (p.arms - 1).max(1);
            }
            ui.label(p.arms.to_string());
            if ui.add(pill("+")).clicked() {
                p.arms = (p.arms + 1).min(12);
            }
        });
    }

    heading(ui, "Line properties");
    match style {
        LineStyle::Image => {
            ui.horizontal(|ui| {
                if ui.add(pill("Choose PNG")).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("PNG images", &["png"])
                        .pick_file()
                    && let Some(copy) = import_image(&path)
                {
                    p.image_path = copy;
                }
                if ui.add(pill("Remove image")).clicked() {
                    p.image_path.clear();
                }
            });
            slider(ui, "Image size", &mut p.image_size, 8..=400);
        }
        LineStyle::Text => {
            ui.add(
                egui::TextEdit::singleline(&mut p.text)
                    .char_limit(4)
                    .hint_text("Up to 4 characters")
                    .background_color(pal(ui).surface)
                    .desired_width(f32::INFINITY),
            );
            slider(ui, "Size", &mut p.length, 1..=100);
        }
        _ => {
            slider(ui, "Length", &mut p.length, 1..=100);
            slider(ui, "Thickness", &mut p.thickness, 1..=20);
            slider(ui, "Gap", &mut p.gap, 0..=60);
            if matches!(style, LineStyle::ChevronIn | LineStyle::ChevronOut) {
                slider(ui, "Angle", &mut p.angle, 10..=170);
                slider(ui, "Roundness", &mut p.roundness, 0..=100);
            }
        }
    }
    slider(ui, "Rotation", &mut p.rotation, 0..=359);
    slider(ui, "Blur", &mut p.blur, 0..=8);
    slider(ui, "Opacity %", &mut p.opacity, 5..=100);

    heading(ui, "Ring");
    check(ui, &mut p.circle, "Show ring");
    if p.circle {
        slider(ui, "Radius", &mut p.radius, 2..=150);
        slider(ui, "Width", &mut p.circle_thickness, 1..=20);
    }
}

fn dot_controls(state: &mut State, ui: &mut egui::Ui, p: &mut Profile) {
    heading(ui, "Appearance");
    check(ui, &mut p.dot, "Show center dot");
    let mut same = p.dot_color.is_empty();
    check(ui, &mut same, "Same color as lines");
    if same {
        p.dot_color.clear();
    } else {
        if p.dot_color.is_empty() {
            p.dot_color = p.color.clone();
        }
        // An empty box while typing must not snap back to "same color".
        color_picker(ui, &mut p.dot_color);
        if p.dot_color.is_empty() {
            p.dot_color = "#".into();
        }
    }
    heading(ui, "Style");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for name in DOT_STYLES {
            let preview = Profile {
                cross: false,
                dot: true,
                dot_size: 14,
                dot_style: name.into(),
                ..sample()
            };
            if style_tile(state, ui, name, p.dot_style == name, Some(preview)) {
                p.dot_style = name.into();
                p.dot = true;
            }
        }
    });
    heading(ui, "Dot properties");
    slider(ui, "Size", &mut p.dot_size, 1..=30);
}

fn outline_controls(ui: &mut egui::Ui, p: &mut Profile) {
    heading(ui, "Appearance");
    check(ui, &mut p.outline, "Show outline");
    color_picker(ui, &mut p.outline_color);
    ui.horizontal(|ui| {
        if ui.add(pill("Black")).clicked() {
            p.outline_color = "#000000".into();
        }
    });
    heading(ui, "Outline properties");
    slider(ui, "Width", &mut p.outline_size, 1..=6);
}

fn pixel_controls(state: &mut State, ui: &mut egui::Ui, p: &mut Profile, is_layer: bool) {
    heading(ui, "Grid size");
    let sizes: Vec<(String, i32)> = PIXEL_SIZES.iter().map(|s| (s.to_string(), *s)).collect();
    let options: Vec<(&str, i32)> = sizes.iter().map(|(l, v)| (l.as_str(), *v)).collect();
    if let Some(new) = segmented(ui, &options, p.pixel_size) {
        resample(p, new);
    }

    heading(ui, "Paint");
    ui.horizontal(|ui| {
        ui.color_edit_button_srgba(&mut state.paint);
        let mut hex = format!(
            "#{:02X}{:02X}{:02X}",
            state.paint.r(),
            state.paint.g(),
            state.paint.b()
        );
        ui.label(&hex);
        if state.paint.a() < 255 {
            state.paint = Color32::from_rgb(state.paint.r(), state.paint.g(), state.paint.b());
        }
        hex.clear();
    });
    ui.horizontal_wrapped(|ui| {
        for swatch in super::widgets::SWATCHES {
            let [r, g, b] = render::parse_color(swatch).unwrap_or_default();
            let button = egui::Button::new("")
                .fill(Color32::from_rgb(r, g, b))
                .stroke(Stroke::new(1.0, pal(ui).line))
                .corner_radius(super::widgets::PILL)
                .min_size(vec2(28.0, 28.0));
            if ui.add(button).on_hover_text(swatch).clicked() {
                state.paint = Color32::from_rgb(r, g, b);
            }
        }
        let black = egui::Button::new("")
            .fill(Color32::BLACK)
            .corner_radius(super::widgets::PILL)
            .min_size(vec2(28.0, 28.0));
        if ui.add(black).on_hover_text("#000000").clicked() {
            state.paint = Color32::BLACK;
        }
    });
    ui.horizontal(|ui| {
        check(ui, &mut state.mirror_x, "Mirror left-right");
        check(ui, &mut state.mirror_y, "Mirror up-down");
    });

    heading(ui, "Tools");
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(pill("From shapes"))
            .on_hover_text("Replace the grid with the current shape crosshair")
            .clicked()
        {
            let n = p.pixel_size as usize;
            let grid = rasterize_to_grid(p, n);
            p.set_pixel_bytes(&grid);
        }
        if ui.add(pill("Clear")).clicked() {
            p.pixels.clear();
        }
    });

    heading(ui, "Display");
    slider(ui, "Pixel scale", &mut p.pixel_scale, 1..=4);
    slider(ui, "Rotation", &mut p.rotation, 0..=359);
    slider(ui, "Opacity %", &mut p.opacity, 5..=100);

    position_controls(ui, p, is_layer);
    ui.add_space(8.0);
}

/// Changes the grid size, keeping the painting centred.
fn resample(p: &mut Profile, new_size: i32) {
    let (old, new) = (p.pixel_size as usize, new_size as usize);
    let old_pixels = p.pixel_bytes();
    p.pixel_size = new_size;
    let Some(old_pixels) = old_pixels else {
        p.pixels.clear();
        return;
    };
    let mut out = vec![0u8; new * new * 4];
    for y in 0..new {
        for x in 0..new {
            // Cell (x, y) in the new grid sits at (x - new/2) from the centre.
            let (ox, oy) = (
                x as i32 - new as i32 / 2 + old as i32 / 2,
                y as i32 - new as i32 / 2 + old as i32 / 2,
            );
            if ox < 0 || oy < 0 || ox >= old as i32 || oy >= old as i32 {
                continue;
            }
            let from = (oy as usize * old + ox as usize) * 4;
            let to = (y * new + x) * 4;
            out[to..to + 4].copy_from_slice(&old_pixels[from..from + 4]);
        }
    }
    p.set_pixel_bytes(&out);
}

fn merge(p: &mut Profile) -> Option<()> {
    let mut image = render::render(p);
    if !(8..=400).contains(&image.size) {
        return None;
    }
    for pixel in image.pixels.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if let Some(divisor) = std::num::NonZeroU32::new(alpha) {
            for channel in &mut pixel[..3] {
                *channel = ((u32::from(*channel) * 255 + alpha / 2) / divisor).min(255) as u8;
            }
        }
    }
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, image.size as u32, image.size as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(&image.pixels).ok()?;
        writer.finish().ok()?;
    }
    let path = crate::profile::store_image(&bytes)?;
    *p = Profile {
        name: p.name.clone(),
        favorite: p.favorite,
        folder: p.folder.clone(),
        application: p.application.clone(),
        shortcut: p.shortcut,
        offset_x: p.offset_x,
        offset_y: p.offset_y,
        image_path: path,
        line_style: "Image".into(),
        image_size: image.size as i32,
        outline: false,
        ..Default::default()
    };
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mirrored_painting_fills_all_four_corners() {
        let n = 16;
        let mut pixels = vec![0u8; n * n * 4];
        assert!(put(&mut pixels, n, 2, 3, [255, 0, 0, 255], true, true));
        for (x, y) in [(2, 3), (13, 3), (2, 12), (13, 12)] {
            assert_eq!(pixels[(y * n + x) * 4], 255, "cell ({x}, {y})");
        }
        assert!(
            !put(&mut pixels, n, 2, 3, [255, 0, 0, 255], true, true),
            "repainting changes nothing"
        );
    }

    #[test]
    fn resizing_the_grid_keeps_the_painting_centred() {
        let mut p = Profile {
            pixel_mode: true,
            pixel_size: 16,
            ..Default::default()
        };
        let mut grid = vec![0u8; 16 * 16 * 4];
        grid[(8 * 16 + 8) * 4..(8 * 16 + 8) * 4 + 4].copy_from_slice(&[9, 9, 9, 255]);
        p.set_pixel_bytes(&grid);
        resample(&mut p, 32);
        let bytes = p.pixel_bytes().unwrap();
        assert_eq!(
            bytes[(16 * 32 + 16) * 4 + 3],
            255,
            "the same cell next to the centre"
        );
        resample(&mut p, 16);
        assert_eq!(p.pixel_bytes().unwrap(), grid);
    }
}
