//! Profiles, settings file and share codes. Settings live in %APPDATA%\RTCL.

use std::path::PathBuf;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use crate::hotkey::Hotkey;

const CODE_PREFIX: &str = "RT1:";
const MAX_CODE_LEN: usize = 24_000;
pub const PIXEL_SIZES: [i32; 4] = [16, 24, 32, 48];

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Profile {
    pub name: String,
    pub color: String,
    /// One of `shapes::LINE_STYLES`. Empty in settings saved before styles existed.
    #[serde(default)]
    pub line_style: String,
    pub arms: i32,
    pub blur: i32,
    /// Opening angle of a chevron, in degrees.
    pub angle: i32,
    /// Corner rounding of a chevron, 0 to 100.
    pub roundness: i32,
    pub text: String,
    /// One of `shapes::DOT_STYLES`.
    pub dot_style: String,
    /// Empty means the same colour as the lines.
    pub dot_color: String,
    pub outline_color: String,
    pub image_path: String,
    pub cross: bool,
    pub dot: bool,
    pub circle: bool,
    #[serde(rename = "TStyle")]
    pub t_style: bool,
    pub outline: bool,
    pub length: i32,
    pub thickness: i32,
    pub gap: i32,
    pub dot_size: i32,
    pub radius: i32,
    pub circle_thickness: i32,
    pub outline_size: i32,
    pub rotation: i32,
    pub opacity: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub image_size: i32,
    /// Hand-painted crosshair: a square grid of RGBA pixels, base64 encoded.
    pub pixel_mode: bool,
    pub pixel_size: i32,
    pub pixel_scale: i32,
    pub pixels: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "Default".into(),
            color: "#00FF66".into(),
            line_style: "Rectangle".into(),
            arms: 4,
            blur: 0,
            angle: 60,
            roundness: 0,
            text: "+".into(),
            dot_style: "Square".into(),
            dot_color: String::new(),
            outline_color: "#000000".into(),
            image_path: String::new(),
            cross: true,
            dot: false,
            circle: false,
            t_style: false,
            outline: true,
            length: 8,
            thickness: 2,
            gap: 4,
            dot_size: 2,
            radius: 14,
            circle_thickness: 2,
            outline_size: 1,
            rotation: 0,
            opacity: 100,
            offset_x: 0,
            offset_y: 0,
            image_size: 64,
            pixel_mode: false,
            pixel_size: 32,
            pixel_scale: 1,
            pixels: String::new(),
        }
    }
}

impl Profile {
    /// Forces every number into its slider range; files and share codes are untrusted.
    pub fn clamp(&mut self) {
        let limit = |v: &mut i32, lo, hi| *v = (*v).clamp(lo, hi);
        limit(&mut self.arms, 1, 12);
        limit(&mut self.blur, 0, 8);
        limit(&mut self.angle, 10, 170);
        limit(&mut self.roundness, 0, 100);
        limit(&mut self.length, 1, 100);
        limit(&mut self.thickness, 1, 20);
        limit(&mut self.gap, 0, 60);
        limit(&mut self.dot_size, 1, 30);
        limit(&mut self.radius, 2, 150);
        limit(&mut self.circle_thickness, 1, 20);
        limit(&mut self.outline_size, 1, 6);
        limit(&mut self.rotation, 0, 359);
        limit(&mut self.opacity, 5, 100);
        limit(&mut self.offset_x, -500, 500);
        limit(&mut self.offset_y, -500, 500);
        limit(&mut self.image_size, 8, 400);
        limit(&mut self.pixel_scale, 1, 4);
        self.text = self.text.chars().take(4).collect();
        if self.line_style.is_empty() {
            self.line_style = if self.image_path.is_empty() {
                "Rectangle".into()
            } else {
                "Image".into()
            };
        }
        // Snap to the nearest allowed grid size.
        self.pixel_size = *PIXEL_SIZES
            .iter()
            .min_by_key(|s| (**s - self.pixel_size).abs())
            .unwrap_or(&32);
        if self.pixel_bytes().is_none() {
            self.pixels.clear();
        }
    }

    /// The painted pixels as straight-alpha RGBA, if the stored data matches the grid size.
    pub fn pixel_bytes(&self) -> Option<Vec<u8>> {
        if self.pixels.is_empty() {
            return None;
        }
        let n = self.pixel_size as usize;
        let bytes = STANDARD.decode(&self.pixels).ok()?;
        (bytes.len() == n * n * 4).then_some(bytes)
    }

    pub fn set_pixel_bytes(&mut self, bytes: &[u8]) {
        self.pixels = if bytes.iter().all(|&b| b == 0) {
            String::new()
        } else {
            STANDARD.encode(bytes)
        };
    }

    pub fn to_share_code(&self) -> String {
        let mut copy = self.clone();
        copy.image_path.clear(); // local paths mean nothing on another PC
        let json = serde_json::to_string(&copy).expect("profile always serialises");
        format!("{CODE_PREFIX}{}", STANDARD.encode(json))
    }

    pub fn from_share_code(code: &str) -> Option<Self> {
        let code = code.trim();
        if code.len() > MAX_CODE_LEN {
            return None;
        }
        let bytes = STANDARD.decode(code.strip_prefix(CODE_PREFIX)?).ok()?;
        let mut profile: Self = serde_json::from_slice(&bytes).ok()?;
        profile.image_path.clear(); // never load a path someone else sent
        profile.clamp();
        Some(profile)
    }
}

/// Ready-made starting points for the Profiles page.
pub fn presets() -> Vec<Profile> {
    let base = Profile::default;
    vec![
        Profile {
            name: "Classic plus".into(),
            length: 10,
            gap: 4,
            ..base()
        },
        Profile {
            name: "Gapped cross".into(),
            length: 6,
            gap: 9,
            color: "#FFFFFF".into(),
            ..base()
        },
        Profile {
            name: "T shape".into(),
            t_style: true,
            length: 9,
            gap: 3,
            color: "#00E5FF".into(),
            ..base()
        },
        Profile {
            name: "Dot".into(),
            cross: false,
            dot: true,
            dot_size: 4,
            color: "#FF2D55".into(),
            ..base()
        },
        Profile {
            name: "Ring".into(),
            cross: false,
            circle: true,
            radius: 12,
            color: "#FFE600".into(),
            ..base()
        },
        Profile {
            name: "Ring and dot".into(),
            cross: false,
            circle: true,
            dot: true,
            radius: 10,
            dot_size: 2,
            color: "#FF00E5".into(),
            ..base()
        },
    ]
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    pub profiles: Vec<Profile>,
    pub selected: usize,
    pub monitor: String,
    /// "System", "Light" or "Dark"; anything else means System.
    pub theme: String,
    /// The crosshair stays hidden after a restart if you hid it.
    pub hidden: bool,
    /// Windows sign-in launches RTCL with the window hidden in the tray.
    pub start_hidden: bool,
    pub toggle_key: Hotkey,
    pub next_key: Hotkey,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            selected: 0,
            monitor: String::new(),
            theme: "System".into(),
            hidden: false,
            start_hidden: true,
            toggle_key: Hotkey::default_toggle(),
            next_key: Hotkey::default_next(),
        }
    }
}

impl Settings {
    pub fn current(&self) -> &Profile {
        &self.profiles[self.selected]
    }

    pub fn dir() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("APPDATA")?).join("RTCL"))
    }

    fn path() -> Option<PathBuf> {
        Some(Self::dir()?.join("settings.json"))
    }

    fn repaired(mut self) -> Self {
        if self.profiles.is_empty() {
            self.profiles.push(Profile::default());
        }
        self.profiles.iter_mut().for_each(Profile::clamp);
        self.selected = self.selected.min(self.profiles.len() - 1);
        if !self.toggle_key.is_valid() {
            self.toggle_key = Hotkey::default_toggle();
        }
        if !self.next_key.is_valid() {
            self.next_key = Hotkey::default_next();
        }
        self
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default().repaired();
        };
        let settings = match std::fs::read_to_string(&path) {
            Ok(text) => {
                serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|_| {
                    // Keep the unreadable file for the user instead of overwriting it.
                    let _ = std::fs::copy(&path, path.with_extension("json.bad"));
                    Self::default()
                })
            }
            Err(_) => Self::default(),
        };
        settings.repaired()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Write then rename, so a crash never leaves half a file.
        let temp = path.with_extension("json.tmp");
        if std::fs::write(&temp, json).is_ok() {
            let _ = std::fs::rename(&temp, &path);
        }
    }
}

/// Copies a chosen PNG next to the settings, so moving the original never breaks the profile.
pub fn import_image(source: &std::path::Path) -> Option<String> {
    let dir = Settings::dir()?.join("images");
    std::fs::create_dir_all(&dir).ok()?;
    let stem = source
        .file_stem()?
        .to_string_lossy()
        .replace(|c: char| !c.is_alphanumeric(), "_");
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let target = dir.join(format!("{stem}-{nonce}.png"));
    std::fs::copy(source, &target).ok()?;
    Some(target.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_code_round_trips_without_the_image_path() {
        let profile = Profile {
            t_style: true,
            gap: 9,
            image_path: r"C:\a.png".into(),
            ..Default::default()
        };
        let decoded = Profile::from_share_code(&profile.to_share_code()).unwrap();
        assert_eq!(
            decoded,
            Profile {
                image_path: String::new(),
                ..profile
            }
        );
    }

    #[test]
    fn hostile_codes_are_rejected_or_clamped() {
        assert!(Profile::from_share_code("RT1:!!!").is_none());
        assert!(Profile::from_share_code("hello").is_none());
        let code = format!(
            "RT1:{}",
            STANDARD.encode(r#"{"Length":999999,"ImagePath":"\\\\host\\x.png"}"#)
        );
        let profile = Profile::from_share_code(&code).unwrap();
        assert_eq!((profile.length, profile.image_path.as_str()), (100, ""));
    }

    #[test]
    fn painted_pixels_survive_a_share_code_and_bad_sizes_are_dropped() {
        let mut profile = Profile {
            pixel_mode: true,
            pixel_size: 16,
            ..Default::default()
        };
        let mut bytes = vec![0u8; 16 * 16 * 4];
        bytes[0..4].copy_from_slice(&[255, 0, 0, 255]);
        profile.set_pixel_bytes(&bytes);
        let decoded = Profile::from_share_code(&profile.to_share_code()).unwrap();
        assert_eq!(decoded.pixel_bytes().unwrap(), bytes);

        let wrong = Profile {
            pixel_size: 24,
            ..profile
        };
        let mut fixed = wrong;
        fixed.clamp();
        assert!(
            fixed.pixels.is_empty(),
            "data that does not match the grid is discarded"
        );
    }

    #[test]
    fn presets_are_valid() {
        for mut preset in presets() {
            let before = preset.clone();
            preset.clamp();
            assert_eq!(preset, before, "{} is out of range", before.name);
        }
    }
}
