//! The designer page: a big zoomable canvas for shapes, and a pixel painter.

use eframe::egui::{self, Color32, CursorIcon, Key, Modifiers, Pos2, Rect, Sense, Stroke, vec2};

use super::widgets::{Pal, card, check, color_picker, heading, pal, pill, segmented, slider};
use super::{Action, App};
use crate::profile::{PIXEL_SIZES, Profile, import_image};
use crate::render::{self, Image, rasterize_to_grid};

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

pub struct State {
    zoom: f32,
    grid: bool,
    bg: Bg,
    shot: Option<egui::TextureHandle>,
    paint: Color32,
    mirror_x: bool,
    mirror_y: bool,
    texture: Option<(Profile, egui::TextureHandle)>,
    last_cell: Option<(i32, i32)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            zoom: 10.0,
            grid: true,
            bg: Bg::Dark,
            shot: None,
            paint: Color32::from_rgb(0, 255, 102),
            mirror_x: true,
            mirror_y: true,
            texture: None,
            last_cell: None,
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
                            if profile.pixel_mode {
                                pixel_controls(state, ui, profile);
                            } else {
                                shape_controls(ui, profile);
                            }
                        });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ui, |ui| {
                card(ui, |ui| {
                    if let Some(next) = toolbar(state, ui, profile, can_undo, can_redo) {
                        action = Some(next);
                    }
                    ui.add_space(6.0);
                    canvas(state, ui, profile);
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
        if let Some(mode) = segmented(
            ui,
            &[("Shapes", false), ("Pixels", true)],
            profile.pixel_mode,
        ) {
            profile.pixel_mode = mode;
        }
        ui.add_space(12.0);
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

fn canvas(state: &mut State, ui: &mut egui::Ui, profile: &mut Profile) {
    let colors = pal(ui);
    let hint_height = 24.0;
    let size = vec2(
        ui.available_width(),
        (ui.available_height() - hint_height).max(120.0),
    );
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let painter = ui.painter_at(rect);
    paint_background(state, &painter, rect);

    if profile.pixel_mode {
        pixel_canvas(state, ui, &response, rect, profile, colors);
        ui.weak("Left-drag paints, right-drag erases. Ctrl+Z undoes.");
    } else {
        shape_canvas(state, ui, rect, profile);
        // Dragging on the canvas starts drawing: the shapes become pixels, which are then
        // painted by the same code as Pixels mode. Undo brings the shapes back.
        if response.dragged() {
            let n = PIXEL_SIZES
                .into_iter()
                .find(|&s| s as usize >= render::render(profile).size)
                .unwrap_or(48);
            if profile.pixel_bytes().is_none() || profile.pixel_size != n {
                profile.pixel_size = n;
                let grid = rasterize_to_grid(profile, n as usize);
                profile.set_pixel_bytes(&grid);
            }
            profile.pixel_mode = true;
        }
        if response.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        ui.weak("Drag on the canvas to draw. Ctrl+Z undoes.");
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

fn position_controls(ui: &mut egui::Ui, p: &mut Profile) {
    heading(ui, "Position (pixels from center)");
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

fn shape_controls(ui: &mut egui::Ui, p: &mut Profile) {
    heading(ui, "Shape");
    ui.horizontal_wrapped(|ui| {
        check(ui, &mut p.cross, "Cross");
        check(ui, &mut p.t_style, "T style");
        check(ui, &mut p.dot, "Dot");
        check(ui, &mut p.circle, "Circle");
        check(ui, &mut p.outline, "Outline");
    });

    heading(ui, "Color");
    color_picker(ui, &mut p.color);

    heading(ui, "Size");
    slider(ui, "Length", &mut p.length, 1..=100);
    slider(ui, "Thickness", &mut p.thickness, 1..=20);
    slider(ui, "Gap", &mut p.gap, 0..=60);
    // Dot and circle sliders only show while those shapes are on.
    if p.dot {
        slider(ui, "Dot size", &mut p.dot_size, 1..=30);
    }
    if p.circle {
        slider(ui, "Circle radius", &mut p.radius, 2..=150);
        slider(ui, "Circle width", &mut p.circle_thickness, 1..=20);
    }
    slider(ui, "Outline width", &mut p.outline_size, 1..=6);
    slider(ui, "Rotation", &mut p.rotation, 0..=359);
    slider(ui, "Opacity %", &mut p.opacity, 5..=100);

    position_controls(ui, p);

    heading(ui, "Custom image (replaces the shapes)");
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
    ui.add_space(8.0);
}

fn pixel_controls(state: &mut State, ui: &mut egui::Ui, p: &mut Profile) {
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

    position_controls(ui, p);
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
