//! Turns a profile into pixels. The overlay, the designer and the tray icon all use this.

use std::fs::File;
use std::io::BufReader;
use std::sync::{Arc, Mutex};

use crate::profile::Profile;
use crate::shapes::{Dot, LineStyle, Lines, TextMask, line_style};

const SAMPLES: i32 = 4;

/// Square premultiplied-RGBA image; the screen centre sits at (size / 2, size / 2).
pub struct Bitmap {
    pub size: usize,
    pub pixels: Vec<u8>,
}

impl Bitmap {
    #[cfg(test)]
    fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let half = self.size as i32 / 2;
        let i = ((y + half) as usize * self.size + (x + half) as usize) * 4;
        self.pixels[i..i + 4].try_into().unwrap()
    }
}

/// A decoded custom crosshair image (straight-alpha RGBA).
pub struct Image {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

impl Image {
    /// Width, height and straight-alpha RGBA bytes.
    pub fn parts(&self) -> (usize, usize, &[u8]) {
        (self.width, self.height, &self.rgba)
    }
}

impl Image {
    pub fn from_rgba(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        Self {
            width,
            height,
            rgba,
        }
    }

    pub fn load(path: &str) -> Option<Self> {
        Self::decode(BufReader::new(File::open(path).ok()?))
    }
    pub fn decode(input: impl std::io::BufRead + std::io::Seek) -> Option<Self> {
        let mut decoder = png::Decoder::new(input);
        decoder.set_transformations(
            png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
        );
        let mut reader = decoder.read_info().ok()?;
        let (w, h) = (reader.info().width, reader.info().height);
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return None;
        }
        let mut data = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut data).ok()?;
        data.truncate(info.buffer_size());
        let rgba = match info.color_type {
            png::ColorType::Rgba => data,
            png::ColorType::GrayscaleAlpha => data
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            _ => return None,
        };
        Some(Self::from_rgba(w as usize, h as usize, rgba))
    }
}

/// A few decoded images are kept, so dragging a slider never re-reads a file and layers
/// that each hold an image do not push each other out.
type ImageCache = Mutex<Vec<(String, Option<Arc<Image>>)>>;
static CACHE: ImageCache = Mutex::new(Vec::new());
const IMAGE_CACHE_SIZE: usize = 6;

fn image_for(p: &Profile) -> Option<Arc<Image>> {
    let key = if p.pixel_mode {
        format!("px:{}:{}", p.pixel_size, p.pixels)
    } else if p.image_path.is_empty() || line_style(p) != LineStyle::Image {
        return None;
    } else {
        p.image_path.clone()
    };
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = cache.iter().position(|(cached, _)| *cached == key) {
        let entry = cache.remove(at);
        let image = entry.1.clone();
        cache.push(entry);
        return image;
    }
    let image = if p.pixel_mode {
        let n = p.pixel_size as usize;
        p.pixel_bytes()
            .map(|bytes| Arc::new(Image::from_rgba(n, n, bytes)))
    } else {
        Image::load(&p.image_path).map(Arc::new)
    };
    if cache.len() >= IMAGE_CACHE_SIZE {
        cache.remove(0);
    }
    cache.push((key, image.clone()));
    image
}

pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

/// Image pixels per screen pixel.
fn image_scale(p: &Profile, image: &Image) -> f32 {
    if p.pixel_mode {
        p.pixel_scale as f32
    } else {
        p.image_size as f32 / image.width.max(image.height) as f32
    }
}

/// Distance from the centre to the furthest pixel that can be drawn.
fn half_size(p: &Profile, image: Option<&Image>, lines: &Lines, text: Option<&TextMask>) -> i32 {
    let reach = if let Some(image) = image {
        (image.width.max(image.height) as f32 * image_scale(p, image) / 2.0).ceil() + 1.0
    } else {
        let outline = if p.outline { p.outline_size } else { 0 };
        let lines = match text {
            _ if !p.cross => 0.0,
            Some(mask) => mask.reach(),
            None => lines.reach(),
        };
        let dot = if p.dot { Dot::new(p).reach() } else { 0.0 };
        let circle = if p.circle {
            (p.radius + p.circle_thickness) as f32
        } else {
            0.0
        };
        lines.max(dot).max(circle) + outline as f32
    };
    let reach = if p.rotation % 90 == 0 {
        reach
    } else {
        reach * std::f32::consts::SQRT_2
    };
    reach.ceil() as i32 + 2 + p.blur * 2
}

/// Box blur of premultiplied RGBA, one direction then the other.
fn blur(pixels: &mut [u8], size: usize, radius: usize) {
    for horizontal in [true, false] {
        let source = pixels.to_vec();
        for y in 0..size {
            for x in 0..size {
                let mut sum = [0u32; 4];
                let at = if horizontal { x } else { y };
                for k in at.saturating_sub(radius)..=(at + radius).min(size - 1) {
                    let i = if horizontal {
                        y * size + k
                    } else {
                        k * size + x
                    } * 4;
                    for c in 0..4 {
                        sum[c] += u32::from(source[i + c]);
                    }
                }
                let count = (radius * 2 + 1) as u32;
                for c in 0..4 {
                    pixels[(y * size + x) * 4 + c] = ((sum[c] + count / 2) / count) as u8;
                }
            }
        }
    }
}

/// Draws the profile and every layer on top of it.
pub fn render(p: &Profile) -> Bitmap {
    let mut base = render_layer(p);
    if p.disabled {
        base.pixels.fill(0);
    }
    if p.layers.is_empty() {
        return base;
    }
    let layers: Vec<(Bitmap, i32, i32)> = p
        .layers
        .iter()
        .filter(|l| !l.disabled)
        .map(|l| (render_layer(l), l.offset_x, l.offset_y))
        .collect();
    let reach = |b: &Bitmap, dx: i32, dy: i32| b.size as i32 / 2 + dx.abs().max(dy.abs());
    let half = layers
        .iter()
        .map(|(b, dx, dy)| reach(b, *dx, *dy))
        .chain([reach(&base, 0, 0)])
        .max()
        .unwrap_or(2);
    let size = (half * 2) as usize;
    let mut pixels = vec![0u8; size * size * 4];
    let layers = std::iter::once((base, 0, 0)).chain(layers);
    for (bitmap, dx, dy) in layers {
        let from = half - bitmap.size as i32 / 2;
        for y in 0..bitmap.size {
            for x in 0..bitmap.size {
                let src = (y * bitmap.size + x) * 4;
                let alpha = bitmap.pixels[src + 3];
                if alpha == 0 {
                    continue;
                }
                let (tx, ty) = (from + dx + x as i32, from + dy + y as i32);
                let out = (ty as usize * size + tx as usize) * 4;
                // Premultiplied "over": source plus what shows through it.
                let keep = 255 - u32::from(alpha);
                for c in 0..4 {
                    let over = u32::from(bitmap.pixels[src + c])
                        + (u32::from(pixels[out + c]) * keep + 127) / 255;
                    pixels[out + c] = over.min(255) as u8;
                }
            }
        }
    }
    Bitmap { size, pixels }
}

const BITMAP_CACHE_SIZE: usize = 8;
type BitmapCache = Mutex<Vec<(Profile, Arc<Bitmap>)>>;
static BITMAPS: BitmapCache = Mutex::new(Vec::new());

/// Like `render`, but remembers the last few results, so toggling or cycling profiles with
/// a hotkey never redraws a crosshair that was already drawn.
pub fn render_cached(p: &Profile) -> Arc<Bitmap> {
    let mut cache = BITMAPS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(at) = cache.iter().position(|(cached, _)| cached == p) {
        let entry = cache.remove(at);
        let bitmap = entry.1.clone();
        cache.push(entry);
        return bitmap;
    }
    drop(cache);
    let bitmap = Arc::new(render(p));
    let mut cache = BITMAPS.lock().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= BITMAP_CACHE_SIZE {
        cache.remove(0);
    }
    cache.push((p.clone(), bitmap.clone()));
    bitmap
}

fn render_layer(p: &Profile) -> Bitmap {
    let image = image_for(p);
    if p.pixel_mode && image.is_none() {
        // Nothing painted yet.
        return Bitmap {
            size: 4,
            pixels: vec![0; 4 * 4 * 4],
        };
    }
    let image = image.as_deref();
    let style = line_style(p);
    let lines = Lines::new(p);
    let text = (style == LineStyle::Text && p.cross)
        .then(|| TextMask::new(&p.text, (p.length * 3) as f32))
        .flatten();
    let half = half_size(p, image, &lines, text.as_ref());
    let size = (half * 2) as usize;
    let solid = |hex: &str, fallback: [u8; 3]| {
        let [r, g, b] = parse_color(hex).unwrap_or(fallback);
        [f32::from(r), f32::from(g), f32::from(b), 255.0]
    };
    let fill = solid(&p.color, [0, 255, 0]);
    let [r, g, b, _] = fill;
    let dot_fill = solid(&p.dot_color, [r as u8, g as u8, b as u8]);
    let edge = solid(&p.outline_color, [0, 0, 0]);
    let (sin, cos) = (p.rotation as f32).to_radians().sin_cos();
    let dot = p.dot.then(|| Dot::new(p));
    let grow = p.outline.then_some(p.outline_size as f32);
    let straight = matches!(style, LineStyle::Rectangle | LineStyle::TShape);
    let hub_half = p.thickness as f32 / 2.0;
    let hub_center = if p.thickness % 2 == 1 { 0.5 } else { 0.0 };
    // Centre the circle on the cross, which is half a pixel off for odd widths.
    let circle_center = hub_center;
    let (radius, ring) = (p.radius as f32, p.circle_thickness as f32 / 2.0);

    // Premultiplied colour of one point, topmost layer first.
    let shade = |x: f32, y: f32| -> [f32; 4] {
        if let Some(img) = image {
            let scale = image_scale(p, img);
            let u = x / scale + img.width as f32 / 2.0;
            let v = y / scale + img.height as f32 / 2.0;
            if u < 0.0 || v < 0.0 || u >= img.width as f32 || v >= img.height as f32 {
                return [0.0; 4];
            }
            let i = (v as usize * img.width + u as usize) * 4;
            let alpha = img.rgba[i + 3] as f32 / 255.0;
            return [
                img.rgba[i] as f32 * alpha,
                img.rgba[i + 1] as f32 * alpha,
                img.rgba[i + 2] as f32 * alpha,
                alpha * 255.0,
            ];
        }
        if dot.is_some_and(|d| d.contains(x, y, 0.0)) {
            return dot_fill;
        }
        if p.cross && lines.contains(x, y, 0.0) {
            return fill;
        }
        let cover = text.as_ref().map_or(0.0, |t| t.at(x, y));
        let outlined = grow.is_some_and(|o| {
            dot.is_some_and(|d| d.contains(x, y, o))
                || (p.cross && lines.contains(x, y, o))
                || text.as_ref().is_some_and(|t| t.near(x, y, o))
        });
        if outlined {
            // Where the arms nearly meet, the outline would leave a black hole at the centre.
            // Fill it with the crosshair colour instead.
            if p.cross
                && straight
                && (x - hub_center).abs() < hub_half
                && (y - hub_center).abs() < hub_half
            {
                return fill;
            }
            // Text edges are soft, so blend them into the outline.
            return std::array::from_fn(|c| fill[c] * cover + edge[c] * (1.0 - cover));
        }
        if cover > 0.0 {
            return fill.map(|v| v * cover);
        }
        if p.circle {
            let off = ((x - circle_center).hypot(y - circle_center) - radius).abs();
            if off <= ring {
                return fill;
            }
            if grow.is_some_and(|o| off <= ring + o) {
                return edge;
            }
        }
        [0.0; 4]
    };

    let opacity = p.opacity as f32 / 100.0;
    let step = 1.0 / SAMPLES as f32;
    let mut pixels = Vec::with_capacity(size * size * 4);
    for py in -half..half {
        for px in -half..half {
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = px as f32 + (sx as f32 + 0.5) * step;
                    let y = py as f32 + (sy as f32 + 0.5) * step;
                    // Rotate the sample backwards instead of rotating the shapes.
                    let color = shade(x * cos + y * sin, y * cos - x * sin);
                    for c in 0..4 {
                        sum[c] += color[c];
                    }
                }
            }
            let scale = opacity / (SAMPLES * SAMPLES) as f32;
            pixels.extend(sum.map(|v| (v * scale).round() as u8));
        }
    }
    if p.blur > 0 {
        blur(&mut pixels, size, p.blur as usize);
    }
    Bitmap { size, pixels }
}

/// Straight-alpha RGBA of the shape crosshair on an `n` x `n` grid centred on the crosshair.
/// Used by the designer to turn shapes into paintable pixels.
pub fn rasterize_to_grid(p: &Profile, n: usize) -> Vec<u8> {
    let shape = Profile {
        pixel_mode: false,
        layers: Vec::new(),
        image_path: String::new(),
        opacity: 100,
        ..p.clone()
    };
    let bitmap = render(&shape);
    let (half, grid_half) = (bitmap.size as i32 / 2, n as i32 / 2);
    let mut out = vec![0u8; n * n * 4];
    for gy in 0..n as i32 {
        for gx in 0..n as i32 {
            let (bx, by) = (gx - grid_half + half, gy - grid_half + half);
            if bx < 0 || by < 0 || bx >= bitmap.size as i32 || by >= bitmap.size as i32 {
                continue;
            }
            let i = (by as usize * bitmap.size + bx as usize) * 4;
            let alpha = bitmap.pixels[i + 3] as f32;
            if alpha == 0.0 {
                continue;
            }
            let o = (gy as usize * n + gx as usize) * 4;
            for c in 0..3 {
                out[o + c] = (bitmap.pixels[i + c] as f32 * 255.0 / alpha)
                    .round()
                    .min(255.0) as u8;
            }
            out[o + 3] = alpha as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN: [u8; 4] = [0, 255, 102, 255];
    const BLACK: [u8; 4] = [0, 0, 0, 255];
    const CLEAR: [u8; 4] = [0; 4];

    #[test]
    fn default_cross_is_crisp_and_symmetric() {
        let bitmap = render(&Profile::default());
        // Right arm covers x 5..13, y -1..1, with a one pixel outline around it.
        assert_eq!(bitmap.at(5, 0), GREEN);
        assert_eq!(bitmap.at(12, -1), GREEN);
        assert_eq!(bitmap.at(13, 0), BLACK);
        assert_eq!(bitmap.at(5, 1), BLACK);
        assert_eq!(bitmap.at(0, 0), CLEAR);
        assert_eq!(bitmap.at(-13, 0), GREEN);
        assert_eq!(bitmap.at(0, -13), GREEN);
        assert_eq!(bitmap.at(0, 12), GREEN);
    }

    #[test]
    fn dot_outline_has_no_corner_pixels() {
        let dot = Profile {
            cross: false,
            dot: true,
            dot_size: 4,
            ..Default::default()
        };
        let bitmap = render(&dot);
        // Dot covers -2..2 on both axes, with a one pixel outline.
        assert_eq!(bitmap.at(0, 0), GREEN);
        assert_eq!(bitmap.at(2, 0), BLACK);
        assert_eq!(bitmap.at(0, -3), BLACK);
        assert_eq!(bitmap.at(2, 2), CLEAR);
        assert_eq!(bitmap.at(-3, -3), CLEAR);
    }

    #[test]
    fn outlined_cross_with_no_gap_has_a_filled_centre() {
        let closed = Profile {
            gap: 0,
            ..Default::default()
        };
        assert_eq!(render(&closed).at(0, 0), GREEN);
        assert_eq!(render(&closed).at(-1, -1), GREEN);
        // With a wide gap the middle stays empty.
        assert_eq!(render(&Profile::default()).at(0, 0), CLEAR);
    }

    #[test]
    fn t_style_drops_the_top_arm_until_rotated() {
        let t = Profile {
            t_style: true,
            ..Default::default()
        };
        assert_eq!(render(&t).at(0, -8), CLEAR);
        let flipped = Profile { rotation: 180, ..t };
        assert_eq!(render(&flipped).at(0, -8), GREEN);
        assert_eq!(render(&flipped).at(0, 8), CLEAR);
    }

    #[test]
    fn every_line_and_dot_style_draws_inside_its_bitmap() {
        for (style, name, _) in crate::shapes::LINE_STYLES {
            if style == LineStyle::Image {
                continue;
            }
            for dot_style in crate::shapes::DOT_STYLES {
                let p = Profile {
                    line_style: name.into(),
                    dot_style: dot_style.into(),
                    dot: true,
                    dot_size: 5,
                    arms: 5,
                    blur: 2,
                    ..Default::default()
                };
                let b = render(&p);
                let visible = b.pixels.chunks(4).any(|c| c[3] > 0);
                assert!(visible, "{name} {dot_style} drew nothing");
                for i in 0..b.size {
                    assert_eq!(b.pixels[i * 4 + 3], 0, "{name} is clipped");
                }
            }
        }
    }

    #[test]
    fn layers_are_drawn_on_top_and_offset_from_the_centre() {
        let dot = Profile {
            cross: false,
            dot: true,
            dot_size: 2,
            outline: false,
            color: "#FF0000".into(),
            ..Default::default()
        };
        let p = Profile {
            layers: vec![Profile {
                offset_x: 30,
                offset_y: -20,
                ..dot.clone()
            }],
            ..Default::default()
        };
        let bitmap = render(&p);
        assert_eq!(bitmap.at(5, 0), GREEN, "the base is unchanged");
        assert_eq!(bitmap.at(30, -20), [255, 0, 0, 255]);
        assert_eq!(bitmap.at(0, 0), CLEAR);
        // A layer on the same spot covers the base.
        let covered = Profile {
            layers: vec![Profile {
                cross: true,
                gap: 4,
                length: 8,
                outline: false,
                color: "#0000FF".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(render(&covered).at(5, 0), [0, 0, 255, 255]);
    }

    #[test]
    fn cached_renders_match_fresh_ones() {
        let p = Profile::default();
        assert_eq!(render_cached(&p).pixels, render(&p).pixels);
        assert!(Arc::ptr_eq(&render_cached(&p), &render_cached(&p)));
    }

    #[test]
    fn opacity_scales_alpha() {
        let p = Profile {
            opacity: 50,
            ..Default::default()
        };
        assert_eq!(render(&p).at(8, 0)[3], 128);
    }

    #[test]
    fn largest_shapes_stay_inside_the_bitmap() {
        let p = Profile {
            length: 100,
            gap: 60,
            thickness: 20,
            outline_size: 6,
            rotation: 45,
            ..Default::default()
        };
        let bitmap = render(&p);
        let edge = (0..bitmap.size).all(|i| bitmap.pixels[i * 4 + 3] == 0);
        assert!(edge);
    }

    #[test]
    fn painted_pixel_lands_exactly_where_it_was_painted() {
        let mut p = Profile {
            pixel_mode: true,
            pixel_size: 16,
            ..Default::default()
        };
        let mut grid = vec![0u8; 16 * 16 * 4];
        // Cell (8, 8) is the first cell right of and below the centre.
        grid[(8 * 16 + 8) * 4..(8 * 16 + 8) * 4 + 4].copy_from_slice(&[255, 0, 0, 255]);
        p.set_pixel_bytes(&grid);
        let bitmap = render(&p);
        assert_eq!(bitmap.at(0, 0), [255, 0, 0, 255]);
        assert_eq!(bitmap.at(-1, 0), CLEAR);
        assert_eq!(bitmap.at(1, 1), CLEAR);
    }

    #[test]
    fn shapes_convert_to_grid_pixels_without_moving() {
        let grid = rasterize_to_grid(&Profile::default(), 32);
        let at = |x: i32, y: i32| {
            let i = ((y + 16) as usize * 32 + (x + 16) as usize) * 4;
            [grid[i], grid[i + 1], grid[i + 2], grid[i + 3]]
        };
        assert_eq!(at(5, 0), GREEN);
        assert_eq!(at(13, 0), BLACK);
        assert_eq!(at(0, 0), CLEAR);
    }
}
