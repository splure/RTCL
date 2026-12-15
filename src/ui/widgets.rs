//! Theme palettes and the small widgets every page shares.

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, CornerRadius, FontFamily, Stroke};

use crate::render::parse_color;

/// Colours for one theme: grey page, cards, one blue accent.
#[derive(Clone, Copy)]
pub struct Pal {
    pub accent: Color32,
    pub accent_hover: Color32,
    pub background: Color32,
    pub card: Color32,
    pub surface: Color32,
    pub surface_hover: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub thumb: Color32,
    pub danger: Color32,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const LIGHT: Pal = Pal {
    accent: rgb(0, 113, 227),
    accent_hover: rgb(0, 119, 237),
    background: rgb(245, 245, 247),
    card: rgb(255, 255, 255),
    surface: rgb(232, 232, 237),
    surface_hover: rgb(222, 222, 227),
    line: rgb(210, 210, 215),
    ink: rgb(29, 29, 31),
    muted: rgb(110, 110, 115),
    thumb: rgb(190, 190, 196),
    danger: rgb(215, 0, 21),
};

const DARK: Pal = Pal {
    accent: rgb(10, 132, 255),
    accent_hover: rgb(64, 156, 255),
    background: rgb(0, 0, 0),
    card: rgb(28, 28, 30),
    surface: rgb(44, 44, 46),
    surface_hover: rgb(58, 58, 60),
    line: rgb(72, 72, 74),
    ink: rgb(245, 245, 247),
    muted: rgb(152, 152, 157),
    thumb: rgb(120, 120, 128),
    danger: rgb(255, 69, 58),
};

pub const PILL: CornerRadius = CornerRadius::same(255);
pub const SWATCHES: [&str; 6] = [
    "#00FF66", "#00E5FF", "#FF2D55", "#FFE600", "#FF00E5", "#FFFFFF",
];

pub fn pal(ui: &egui::Ui) -> Pal {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub fn display_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("display".into()))
}

pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.add_space(14.0);
    ui.label(
        egui::RichText::new(text)
            .font(display_font(17.0))
            .color(pal(ui).ink),
    );
}

pub fn pill(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).corner_radius(PILL)
}

pub fn primary(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    egui::Button::new(egui::RichText::new(text.to_owned()).color(Color32::WHITE))
        .fill(pal(ui).accent)
        .corner_radius(PILL)
}

/// A dim aim-training range behind a crosshair preview: wall, floor, and
/// registration ticks on the centre axes.
pub fn range_scene(painter: &egui::Painter, rect: egui::Rect, radius: u8) {
    let wall = Color32::from_rgb(58, 63, 72);
    let floor = Color32::from_rgb(40, 44, 51);
    let r = f32::from(radius);
    painter.rect_filled(rect, r, wall);
    let horizon = rect.top() + rect.height() * 0.62;
    let below = egui::Rect::from_min_max(egui::pos2(rect.left(), horizon), rect.max);
    painter.rect_filled(
        below,
        CornerRadius {
            nw: 0,
            ne: 0,
            sw: radius,
            se: radius,
        },
        floor,
    );
    painter.line_segment(
        [below.left_top(), below.right_top()],
        Stroke::new(1.0, Color32::from_white_alpha(18)),
    );
    // Ticks at the middle of each edge mark the centre axes.
    let tick = Stroke::new(1.0, Color32::from_white_alpha(70));
    let c = rect.center();
    let inset = 1.0;
    for (a, b) in [
        (
            egui::pos2(c.x, rect.top() + inset),
            egui::pos2(c.x, rect.top() + inset + 6.0),
        ),
        (
            egui::pos2(c.x, rect.bottom() - inset),
            egui::pos2(c.x, rect.bottom() - inset - 6.0),
        ),
        (
            egui::pos2(rect.left() + inset, c.y),
            egui::pos2(rect.left() + inset + 6.0, c.y),
        ),
        (
            egui::pos2(rect.right() - inset, c.y),
            egui::pos2(rect.right() - inset - 6.0, c.y),
        ),
    ] {
        painter.line_segment([a, b], tick);
    }
}

/// A card: white (or charcoal) rounded panel with padding.
pub fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::new()
        .fill(pal(ui).card)
        .corner_radius(18)
        .inner_margin(22)
        .show(ui, |ui| {
            ui.set_min_height(ui.available_height());
            add(ui)
        })
        .inner
}

/// Row of pill buttons where exactly one is on. Returns the newly picked value.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    options: &[(&str, T)],
    current: T,
) -> Option<T> {
    let mut picked = None;
    ui.horizontal(|ui| {
        for &(label, value) in options {
            let on = value == current;
            let text =
                egui::RichText::new(label).color(if on { Color32::WHITE } else { pal(ui).ink });
            let button = egui::Button::new(text).corner_radius(PILL).selected(on);
            if ui.add(button).clicked() && !on {
                picked = Some(value);
            }
        }
    });
    picked
}

/// Checkbox that stays blue whenever it is on, whatever the pointer does.
pub fn check(ui: &mut egui::Ui, value: &mut bool, label: &str) {
    let colors = pal(ui);
    let galley =
        ui.painter()
            .layout_no_wrap(label.into(), egui::FontId::proportional(14.0), colors.ink);
    let box_size = 18.0;
    let size = egui::vec2(box_size + 8.0 + galley.size().x + 10.0, 24.0);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let painter = ui.painter();
    let square = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - box_size / 2.0),
        egui::Vec2::splat(box_size),
    );
    // The box fills and the tick draws in over a short fade.
    let k = ui
        .ctx()
        .animate_bool_with_time(response.id.with("on"), *value, 0.14);
    let on_color = if response.hovered() {
        colors.accent_hover
    } else {
        colors.accent
    };
    painter.rect(
        square,
        5.0,
        colors.card.lerp_to_gamma(on_color, k),
        Stroke::new(1.5, colors.line.lerp_to_gamma(on_color, k)),
        egui::StrokeKind::Inside,
    );
    if k > 0.0 {
        let c = square.center();
        let points = [
            c + egui::vec2(-4.0, 0.5),
            c + egui::vec2(-1.0, 3.5),
            c + egui::vec2(4.5, -3.0),
        ];
        // Draw the first leg during the first half, the second leg during the second.
        let first = (k * 2.0).min(1.0);
        let second = (k * 2.0 - 1.0).max(0.0);
        let mut line = vec![points[0], points[0].lerp(points[1], first)];
        if second > 0.0 {
            line.push(points[1].lerp(points[2], second));
        }
        painter.add(egui::Shape::line(line, Stroke::new(2.0, Color32::WHITE)));
    }
    painter.galley(
        egui::pos2(
            square.right() + 8.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        colors.ink,
    );
}

pub fn slider(ui: &mut egui::Ui, label: &str, value: &mut i32, range: RangeInclusive<i32>) {
    ui.horizontal(|ui| {
        ui.add_sized([100.0, 20.0], |ui: &mut egui::Ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(label)
            })
            .response
        });
        ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(80.0);
        ui.add(egui::Slider::new(value, range));
    });
}

/// Colour swatches plus a hex box. `hex` is "#RRGGBB".
pub fn color_picker(ui: &mut egui::Ui, hex: &mut String) {
    ui.horizontal_wrapped(|ui| {
        for swatch_hex in SWATCHES {
            let [r, g, b] = parse_color(swatch_hex).unwrap_or_default();
            let swatch = egui::Button::new("")
                .fill(Color32::from_rgb(r, g, b))
                .stroke(Stroke::new(1.0, pal(ui).line))
                .corner_radius(PILL)
                .min_size(egui::vec2(28.0, 28.0));
            if ui.add(swatch).on_hover_text(swatch_hex).clicked() {
                *hex = swatch_hex.into();
            }
        }
    });
    ui.add(
        egui::TextEdit::singleline(hex)
            .hint_text("#RRGGBB")
            .background_color(pal(ui).surface)
            .margin(egui::vec2(10.0, 6.0))
            .desired_width(f32::INFINITY),
    );
}

pub fn visuals(base: egui::Visuals, p: Pal) -> egui::Visuals {
    let mut visuals = base;
    visuals.panel_fill = p.background;
    visuals.window_fill = p.background;
    visuals.extreme_bg_color = p.card;
    visuals.override_text_color = Some(p.ink);
    visuals.weak_text_color = Some(p.muted);
    visuals.selection.bg_fill = p.accent;
    visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.slider_trailing_fill = true;
    let widgets = &mut visuals.widgets;
    for (widget, fill) in [
        (&mut widgets.inactive, p.surface),
        (&mut widgets.hovered, p.surface_hover),
        (&mut widgets.active, p.surface_hover),
        (&mut widgets.open, p.surface),
    ] {
        widget.weak_bg_fill = fill;
        widget.bg_fill = fill;
        widget.bg_stroke = Stroke::NONE;
        widget.corner_radius = CornerRadius::same(10);
        widget.fg_stroke = Stroke::new(1.0, p.ink);
    }
    // Slider handles take bg_fill.
    widgets.hovered.bg_fill = p.accent_hover;
    widgets.active.bg_fill = p.accent_hover;
    widgets.inactive.bg_fill = p.thumb;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.ink);
    visuals
}

pub fn setup_style(ctx: &egui::Context) {
    // Geist (SIL Open Font License, see assets/fonts/OFL.txt), compiled in. The rest of
    // egui's list stays behind as a fallback for symbols.
    let mut fonts = egui::FontDefinitions::default();
    let text = include_bytes!("../../assets/fonts/Geist-Regular.otf");
    let display = include_bytes!("../../assets/fonts/Geist-SemiBold.otf");
    fonts
        .font_data
        .insert("geist".into(), egui::FontData::from_static(text).into());
    fonts.font_data.insert(
        "geist-semibold".into(),
        egui::FontData::from_static(display).into(),
    );
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "geist".into());
    let mut heading_stack = vec!["geist-semibold".to_owned()];
    heading_stack.extend(fonts.families[&FontFamily::Proportional].clone());
    fonts
        .families
        .insert(FontFamily::Name("display".into()), heading_stack);
    ctx.set_fonts(fonts);

    ctx.set_visuals_of(egui::Theme::Light, visuals(egui::Visuals::light(), LIGHT));
    ctx.set_visuals_of(egui::Theme::Dark, visuals(egui::Visuals::dark(), DARK));
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 5.0);
        style.spacing.slider_rail_height = 4.0;
        // Hover and press colour changes ease over this long.
        style.animation_time = 0.14;
    });
}
