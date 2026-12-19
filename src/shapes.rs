//! Geometry of the line styles, dot styles and text. Coordinates are screen pixels from the
//! crosshair centre; `grow` widens a shape by that many pixels to make its outline.

use std::f32::consts::{SQRT_2, TAU};

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};

use crate::profile::Profile;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineStyle {
    Rectangle,
    Triangle,
    ChevronIn,
    ChevronOut,
    Arc,
    TShape,
    Text,
    Image,
}

/// Every line style with its stored name and label.
pub const LINE_STYLES: [(LineStyle, &str, &str); 8] = [
    (LineStyle::Rectangle, "Rectangle", "Rectangle"),
    (LineStyle::Triangle, "Triangle", "Triangle"),
    (LineStyle::ChevronIn, "ChevronIn", "Chevron in"),
    (LineStyle::ChevronOut, "ChevronOut", "Chevron out"),
    (LineStyle::Arc, "Arc", "Arc"),
    (LineStyle::TShape, "TShape", "T shape"),
    (LineStyle::Text, "Text", "Text"),
    (LineStyle::Image, "Image", "Image"),
];

pub const DOT_STYLES: [&str; 4] = ["Square", "Diamond", "Circle", "Ring"];

pub fn line_style(p: &Profile) -> LineStyle {
    if p.t_style {
        return LineStyle::TShape; // profiles saved before styles existed
    }
    LINE_STYLES
        .iter()
        .find(|(_, name, _)| *name == p.line_style)
        .map_or(LineStyle::Rectangle, |s| s.0)
}

/// Half a pixel for odd widths, so the arms stay on whole pixels.
fn line_center(p: &Profile) -> f32 {
    if p.thickness % 2 == 1 { 0.5 } else { 0.0 }
}

/// Signed distance to a box of half sizes (hx, hy) with corners of radius `r`.
fn rounded_box(x: f32, y: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let r = r.min(hx).min(hy);
    let (qx, qy) = (x.abs() - (hx - r), y.abs() - (hy - r));
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
}

/// The arms of one profile, with their directions worked out once.
pub struct Lines {
    style: LineStyle,
    /// (sine, cosine) of each arm, clockwise from straight up.
    arms: Vec<(f32, f32)>,
    center: f32,
    start: f32,
    len: f32,
    width: f32,
    /// Half the chevron opening, in radians.
    half_angle: f32,
    roundness: f32,
}

impl Lines {
    pub fn new(p: &Profile) -> Self {
        let style = line_style(p);
        let count = p.arms.max(1);
        let skip_top = usize::from(style == LineStyle::TShape);
        let arms = (0..count)
            .skip(skip_top)
            .map(|i| (i as f32 * TAU / count as f32).sin_cos())
            .collect();
        Self {
            style,
            arms,
            center: line_center(p),
            start: p.thickness as f32 / 2.0 + p.gap as f32,
            len: p.length as f32,
            width: p.thickness as f32,
            half_angle: (p.angle as f32).to_radians() / 2.0,
            roundness: p.roundness as f32 / 100.0,
        }
    }

    pub fn contains(&self, x: f32, y: f32, grow: f32) -> bool {
        if matches!(self.style, LineStyle::Text | LineStyle::Image) {
            return false;
        }
        let (dx, dy) = (x - self.center, y - self.center);
        self.arms.iter().any(|&(sin, cos)| {
            // u runs outward along the arm, v across it.
            let u = dx * sin - dy * cos;
            let v = dx * cos + dy * sin;
            self.arm_contains(u, v, grow)
        })
    }

    fn arm_contains(&self, u: f32, v: f32, grow: f32) -> bool {
        let (a, len, half) = (self.start, self.len, self.width / 2.0);
        let b = a + len;
        match self.style {
            LineStyle::Rectangle | LineStyle::TShape => {
                u >= a - grow && u < b + grow && v.abs() < half + grow
            }
            LineStyle::Triangle => {
                // Tip towards the centre, base outward.
                let base = self.width.max(1.0);
                let inside = u >= a && u <= b && v.abs() <= base * (u - a) / len;
                inside
                    || (grow > 0.0
                        && [
                            ((a, 0.0), (b, base)),
                            ((a, 0.0), (b, -base)),
                            ((b, base), (b, -base)),
                        ]
                        .iter()
                        .any(|&(s, e)| segment_distance((u, v), s, e) <= grow))
            }
            LineStyle::ChevronIn | LineStyle::ChevronOut => {
                let (sin, cos) = self.half_angle.sin_cos();
                let (tip, dir) = if self.style == LineStyle::ChevronIn {
                    (a, 1.0)
                } else {
                    (b, -1.0)
                };
                [sin, -sin].iter().any(|&s| {
                    // Each leg is a box along the line from the tip; the tip end is
                    // pushed back by half the width so the joint has no notch.
                    let (lu, lv) = (dir * cos, s);
                    let back = half;
                    let start = (tip - lu * back, -lv * back);
                    let length = len + back;
                    let (du, dv) = (u - start.0, v - start.1);
                    let t = du * lu + dv * lv;
                    let n = -du * lv + dv * lu;
                    rounded_box(
                        t - length / 2.0,
                        n,
                        length / 2.0,
                        half,
                        half * self.roundness,
                    ) <= grow
                })
            }
            LineStyle::Arc => {
                let radius = a + len;
                let r = u.hypot(v);
                // Each arc covers 60% of its share of the circle.
                let span = TAU / (self.arms.len().max(1) as f32) * 0.3;
                (r - radius).abs() <= half + grow && v.atan2(u).abs() <= span + grow / radius
            }
            LineStyle::Text | LineStyle::Image => false,
        }
    }

    /// Furthest pixel from the centre that an arm can reach, without the outline.
    pub fn reach(&self) -> f32 {
        let extra = match self.style {
            LineStyle::ChevronIn | LineStyle::ChevronOut => self.len,
            _ => self.width,
        };
        self.start + self.len + extra
    }
}

#[derive(Clone, Copy)]
pub struct Dot {
    style: &'static str,
    size: f32,
    center: f32,
}

impl Dot {
    pub fn new(p: &Profile) -> Self {
        let style = DOT_STYLES
            .into_iter()
            .find(|s| *s == p.dot_style)
            .unwrap_or("Square");
        Self {
            style,
            size: p.dot_size as f32,
            center: if p.dot_size % 2 == 1 { 0.5 } else { 0.0 },
        }
    }

    pub fn contains(&self, x: f32, y: f32, grow: f32) -> bool {
        let (dx, dy) = (x - self.center, y - self.center);
        let half = self.size / 2.0;
        match self.style {
            "Diamond" => dx.abs() + dy.abs() <= half + grow * SQRT_2,
            "Circle" => dx.hypot(dy) <= half + grow,
            "Ring" => {
                let width = (self.size / 6.0).max(0.6);
                (dx.hypot(dy) - half).abs() <= width + grow
            }
            _ => {
                // The outline skips the corner squares, so a small dot does not look boxy.
                let (ax, ay) = (dx.abs(), dy.abs());
                ax < half + grow && ay < half + grow && !(ax >= half && ay >= half)
            }
        }
    }

    pub fn reach(&self) -> f32 {
        self.size
    }
}

/// Antialiased coverage of a short piece of text, centred on the crosshair.
pub struct TextMask {
    width: usize,
    height: usize,
    cover: Vec<f32>,
}

impl TextMask {
    pub fn new(text: &str, px: f32) -> Option<Self> {
        let font =
            FontRef::try_from_slice(include_bytes!("../assets/fonts/Geist-SemiBold.otf")).ok()?;
        let scaled = font.as_scaled(PxScale::from(px));
        let mut pen = 0.0;
        let mut glyphs = Vec::new();
        for c in text.chars() {
            let mut glyph = scaled.scaled_glyph(c);
            glyph.position = ab_glyph::point(pen, 0.0);
            pen += scaled.h_advance(glyph.id);
            if let Some(outline) = font.outline_glyph(glyph) {
                glyphs.push(outline);
            }
        }
        let bounds = glyphs
            .iter()
            .map(|g| g.px_bounds())
            .reduce(|a, b| ab_glyph::Rect {
                min: ab_glyph::point(a.min.x.min(b.min.x), a.min.y.min(b.min.y)),
                max: ab_glyph::point(a.max.x.max(b.max.x), a.max.y.max(b.max.y)),
            })?;
        let (width, height) = (bounds.width() as usize, bounds.height() as usize);
        let mut cover = vec![0.0f32; width * height];
        for glyph in &glyphs {
            let b = glyph.px_bounds();
            let (ox, oy) = (
                (b.min.x - bounds.min.x) as usize,
                (b.min.y - bounds.min.y) as usize,
            );
            glyph.draw(|x, y, c| {
                let (x, y) = (ox + x as usize, oy + y as usize);
                if x < width && y < height {
                    let slot = &mut cover[y * width + x];
                    *slot = slot.max(c.min(1.0));
                }
            });
        }
        Some(Self {
            width,
            height,
            cover,
        })
    }

    pub fn at(&self, x: f32, y: f32) -> f32 {
        let u = (x + (self.width / 2) as f32).floor();
        let v = (y + (self.height / 2) as f32).floor();
        if u < 0.0 || v < 0.0 || u >= self.width as f32 || v >= self.height as f32 {
            return 0.0;
        }
        self.cover[v as usize * self.width + u as usize]
    }

    /// True if the text comes within `grow` pixels of the point.
    pub fn near(&self, x: f32, y: f32, grow: f32) -> bool {
        let g = grow as i32;
        (-g..=g).any(|dy| (-g..=g).any(|dx| self.at(x + dx as f32, y + dy as f32) > 0.4))
    }

    pub fn reach(&self) -> f32 {
        self.width.max(self.height) as f32 / 2.0 + 1.0
    }
}
