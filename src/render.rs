//! Turns a profile into pixels. The overlay, the designer and the tray icon all use this.

use std::fs::File;
use std::io::BufReader;
use std::sync::{Arc, Mutex};

use crate::profile::Profile;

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
        let mut decoder = png::Decoder::new(BufReader::new(File::open(path).ok()?));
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

/// One decoded image is kept, so dragging a slider never re-reads the file.
type ImageCache = Mutex<Option<(String, Option<Arc<Image>>)>>;
static CACHE: ImageCache = Mutex::new(None);

fn image_for(p: &Profile) -> Option<Arc<Image>> {
    let key = if p.pixel_mode {
        format!("px:{}:{}", p.pixel_size, p.pixels)
    } else if p.image_path.is_empty() {
        return None;
    } else {
        p.image_path.clone()
    };
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((cached, image)) = cache.as_ref()
        && *cached == key
    {
        return image.clone();
    }
    let image = if p.pixel_mode {
        let n = p.pixel_size as usize;
        p.pixel_bytes()
            .map(|bytes| Arc::new(Image::from_rgba(n, n, bytes)))
    } else {
        Image::load(&p.image_path).map(Arc::new)
    };
    *cache = Some((key, image.clone()));
    image
}

/// Half-open rectangle in pixels relative to the screen centre.
#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        }
    }

    fn contains(&self, x: f32, y: f32, grow: f32) -> bool {
        x >= self.x - grow
            && x < self.x + self.w + grow
            && y >= self.y - grow
            && y < self.y + self.h + grow
    }
}

pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

fn rects(p: &Profile) -> Vec<Rect> {
    let mut rects = Vec::new();
    if p.cross {
        let (t, len, gap) = (p.thickness, p.length, p.gap);
        let (start, end) = (-(t / 2), -(t / 2) + t);
        rects.push(Rect::new(start - gap - len, start, len, t)); // left
        rects.push(Rect::new(end + gap, start, len, t)); // right
        rects.push(Rect::new(start, end + gap, t, len)); // bottom
        if !p.t_style {
            rects.push(Rect::new(start, start - gap - len, t, len)); // top
        }
    }
    rects
}

fn dot_rect(p: &Profile) -> Option<Rect> {
    p.dot
        .then(|| Rect::new(-(p.dot_size / 2), -(p.dot_size / 2), p.dot_size, p.dot_size))
}

impl Rect {
    /// Inside the rectangle grown by `grow`, but not in the four corner squares of the
    /// growth. The outline of a dot then reads as a dot rather than a square.
    fn contains_rounded(&self, x: f32, y: f32, grow: f32) -> bool {
        let outside_x = x < self.x || x >= self.x + self.w;
        let outside_y = y < self.y || y >= self.y + self.h;
        self.contains(x, y, grow) && !(outside_x && outside_y)
    }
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
fn half_size(p: &Profile, image: Option<&Image>) -> i32 {
    let reach = if let Some(image) = image {
        (image.width.max(image.height) as f32 * image_scale(p, image) / 2.0).ceil() as i32 + 1
    } else {
        let outline = if p.outline { p.outline_size } else { 0 };
        let cross = if p.cross {
            p.gap + p.length + p.thickness
        } else {
            0
        };
        let dot = if p.dot { p.dot_size } else { 0 };
        let circle = if p.circle {
            p.radius + p.circle_thickness
        } else {
            0
        };
        cross.max(dot).max(circle) + outline
    };
    let reach = if p.rotation % 90 == 0 {
        reach as f32
    } else {
        reach as f32 * std::f32::consts::SQRT_2
    };
    reach.ceil() as i32 + 2
}

pub fn render(p: &Profile) -> Bitmap {
    let image = image_for(p);
    if p.pixel_mode && image.is_none() {
        // Nothing painted yet.
        return Bitmap {
            size: 4,
            pixels: vec![0; 4 * 4 * 4],
        };
    }
    let image = image.as_deref();
    let half = half_size(p, image);
    let size = (half * 2) as usize;
    let [r, g, b] = parse_color(&p.color).unwrap_or([0, 255, 0]);
    let fill = [r as f32, g as f32, b as f32, 255.0];
    let black = [0.0, 0.0, 0.0, 255.0];
    let (sin, cos) = (p.rotation as f32).to_radians().sin_cos();
    let rects = rects(p);
    let dot = dot_rect(p);
    let grow = p.outline.then_some(p.outline_size as f32);
    let hub = Rect::new(
        -(p.thickness / 2),
        -(p.thickness / 2),
        p.thickness,
        p.thickness,
    );
    // Centre the circle on the cross, which is half a pixel off for odd widths.
    let circle_center = if p.thickness % 2 == 1 { 0.5 } else { 0.0 };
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
        if rects.iter().any(|rect| rect.contains(x, y, 0.0))
            || dot.is_some_and(|d| d.contains(x, y, 0.0))
        {
            return fill;
        }
        if let Some(o) = grow
            && (rects.iter().any(|rect| rect.contains(x, y, o))
                || dot.is_some_and(|d| d.contains_rounded(x, y, o)))
        {
            // Where the arms nearly meet, the outline would leave a black hole at the centre.
            // Fill it with the crosshair colour instead.
            if p.cross && hub.contains(x, y, 0.0) {
                return fill;
            }
            return black;
        }
        if p.circle {
            let off = ((x - circle_center).hypot(y - circle_center) - radius).abs();
            if off <= ring {
                return fill;
            }
            if grow.is_some_and(|o| off <= ring + o) {
                return black;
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
    Bitmap { size, pixels }
}

/// Straight-alpha RGBA of the shape crosshair on an `n` x `n` grid centred on the crosshair.
/// Used by the designer to turn shapes into paintable pixels.
pub fn rasterize_to_grid(p: &Profile, n: usize) -> Vec<u8> {
    let shape = Profile {
        pixel_mode: false,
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
