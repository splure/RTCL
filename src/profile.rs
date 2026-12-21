//! Profiles, settings file and share codes. Settings live in %APPDATA%\RTCL.

use std::path::PathBuf;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use crate::hotkey::Hotkey;

const CODE_PREFIX: &str = "RT1:";
// Room for a painted grid on every layer.
const MAX_CODE_LEN: usize = 160_000;
const MAX_PACK_LEN: usize = 64_000_000;
const MAX_PACK_PROFILES: usize = 1000;
pub const PIXEL_SIZES: [i32; 4] = [16, 24, 32, 48];
pub const MAX_LAYERS: usize = 5;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Profile {
    pub name: String,
    pub favorite: bool,
    pub folder: String,
    pub application: String,
    pub shortcut: Option<Hotkey>,
    pub disabled: bool,
    pub locked: bool,
    pub condition: String,
    pub expand: bool,
    pub spread_percent: i32,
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
    /// Extra shapes drawn on top of this one. Their offsets are relative to this crosshair's
    /// centre; layers never hold layers of their own.
    pub layers: Vec<Profile>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            favorite: false,
            folder: String::new(),
            application: String::new(),
            shortcut: None,
            disabled: false,
            locked: false,
            condition: String::new(),
            expand: true,
            spread_percent: 100,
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
            layers: Vec::new(),
        }
    }
}

impl Profile {
    /// Forces every number into its slider range; files and share codes are untrusted.
    pub fn clamp(&mut self) {
        self.shortcut = self.shortcut.filter(|k| k.is_valid() && k.mods != 0);
        self.layers.truncate(MAX_LAYERS);
        for layer in &mut self.layers {
            layer.layers.clear();
            layer.clamp();
        }
        let limit = |v: &mut i32, lo, hi| *v = (*v).clamp(lo, hi);
        limit(&mut self.spread_percent, 0, 200);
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

    /// Drops local image paths: they mean nothing on another PC, and a path someone else
    /// sent must never be loaded.
    fn scrub(&mut self) {
        self.image_path.clear();
        self.application.clear();
        self.shortcut = None;
        self.layers.iter_mut().for_each(Self::scrub);
    }

    pub fn to_share_code(&self) -> String {
        let mut copy = self.clone();
        copy.scrub();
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
        profile.scrub();
        profile.clamp();
        Some(profile)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Pack {
    rtcl: u32,
    profiles: Vec<Profile>,
}

/// A file holding several profiles, for backups and sharing whole sets.
pub fn export_pack(profiles: &[Profile]) -> Result<String, String> {
    if profiles.len() > MAX_PACK_PROFILES {
        return Err("Too many profiles for one pack (maximum 1,000).".into());
    }
    let mut profiles = profiles.to_vec();
    let mut budget = MAX_PACK_LEN;
    for p in &mut profiles {
        embed(p, &mut budget)?;
        for layer in &mut p.layers {
            embed(layer, &mut budget)?;
        }
    }
    let json = serde_json::to_string(&Pack { rtcl: 2, profiles }).map_err(|e| e.to_string())?;
    if json.len() > MAX_PACK_LEN {
        return Err("Pack exceeds 64 MB.".into());
    }
    Ok(json)
}

fn embed(p: &mut Profile, budget: &mut usize) -> Result<(), String> {
    p.application.clear();
    p.shortcut = None;
    if p.image_path.is_empty() {
        return Ok(());
    }
    let path = &p.image_path;
    if std::fs::metadata(path)
        .map_err(|_| "Missing PNG. Relink it before exporting.")?
        .len()
        > *budget as u64
    {
        return Err("Pack exceeds 64 MB.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    crate::render::Image::decode(std::io::Cursor::new(&bytes)).ok_or("Invalid PNG.")?;
    let encoded = format!("png:{}", STANDARD.encode(bytes));
    *budget = budget
        .checked_sub(encoded.len())
        .ok_or("Pack exceeds 64 MB.")?;
    p.image_path = encoded;
    Ok(())
}

fn restore(p: &mut Profile, version: u32) -> Option<()> {
    p.application.clear();
    p.shortcut = None;
    let source = std::mem::take(&mut p.image_path);
    if version == 2 && !source.is_empty() {
        let bytes = STANDARD.decode(source.strip_prefix("png:")?).ok()?;
        crate::render::Image::decode(std::io::Cursor::new(&bytes))?;
        p.image_path = store_image(&bytes)?;
    }
    Some(())
}

pub fn import_pack(text: &str) -> Option<Vec<Profile>> {
    if text.len() > MAX_PACK_LEN {
        return None;
    }
    let text = text.trim_start_matches('\u{feff}');
    let (mut profiles, version) = match serde_json::from_str::<Pack>(text) {
        Ok(pack) if matches!(pack.rtcl, 1 | 2) => (pack.profiles, pack.rtcl),
        Ok(_) => return None,
        Err(_) => (
            text.lines()
                .filter(|l| !l.trim().is_empty())
                .filter_map(Profile::from_share_code)
                .take(MAX_PACK_PROFILES + 1)
                .collect::<Vec<_>>(),
            1,
        ),
    };
    if profiles.is_empty() || profiles.len() > MAX_PACK_PROFILES {
        return None;
    }
    for p in &mut profiles {
        p.clamp();
        restore(p, version)?;
        for layer in &mut p.layers {
            restore(layer, version)?;
        }
    }
    Some(profiles)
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
        Profile {
            name: "Tiny dot".into(),
            cross: false,
            dot: true,
            dot_size: 2,
            dot_style: "Circle".into(),
            color: "#FFFFFF".into(),
            ..base()
        },
        Profile {
            name: "Thin cross".into(),
            length: 5,
            thickness: 1,
            gap: 2,
            outline: false,
            color: "#00FFFF".into(),
            ..base()
        },
        Profile {
            name: "Chevron".into(),
            line_style: "ChevronIn".into(),
            arms: 1,
            rotation: 180,
            angle: 90,
            length: 6,
            gap: 3,
            color: "#FFE600".into(),
            ..base()
        },
        Profile {
            name: "Arcs".into(),
            line_style: "Arc".into(),
            length: 8,
            gap: 10,
            color: "#FFFFFF".into(),
            ..base()
        },
        Profile {
            name: "Triangles".into(),
            line_style: "Triangle".into(),
            arms: 3,
            length: 6,
            gap: 6,
            color: "#FF2D55".into(),
            ..base()
        },
        Profile {
            name: "X cross".into(),
            rotation: 45,
            length: 6,
            gap: 4,
            ..base()
        },
        Profile {
            name: "Cross in ring".into(),
            length: 5,
            gap: 3,
            color: "#00FF66".into(),
            layers: vec![Profile {
                name: "Ring".into(),
                cross: false,
                circle: true,
                radius: 16,
                circle_thickness: 1,
                color: "#FFFFFF".into(),
                opacity: 70,
                ..base()
            }],
            ..base()
        },
        Profile {
            name: "Dot over chevrons".into(),
            line_style: "ChevronOut".into(),
            length: 5,
            gap: 8,
            color: "#00E5FF".into(),
            layers: vec![Profile {
                name: "Dot".into(),
                cross: false,
                dot: true,
                dot_size: 3,
                dot_style: "Diamond".into(),
                color: "#FF2D55".into(),
                ..base()
            }],
            ..base()
        },
    ]
}

#[derive(Clone, Serialize, Deserialize)]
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
    pub prev_key: Hotkey,
    /// Hides the crosshair while held. Unset by default.
    pub hold_key: Option<Hotkey>,
    /// Ctrl+Alt+1 to 9 jump straight to that profile.
    pub jump_keys: bool,
    /// Ctrl+Alt+arrows move the crosshair one pixel.
    pub nudge_keys: bool,
    pub behavior: crate::behavior::Options,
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
            prev_key: Hotkey::default_prev(),
            hold_key: None,
            jump_keys: false,
            nudge_keys: false,
            behavior: Default::default(),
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
        if !self.prev_key.is_valid() {
            self.prev_key = Hotkey::default_prev();
        }
        if self.hold_key.is_some_and(|k| !k.is_valid()) {
            self.hold_key = None;
        }
        self
    }

    fn read(path: &std::path::Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default().repaired();
        };
        let backup = path.with_extension("json.bak");
        let settings = match Self::read(&path) {
            Some(settings) => {
                // The file that loaded cleanly becomes the fallback for the next bad write.
                let _ = std::fs::copy(&path, &backup);
                settings
            }
            None => {
                if path.exists() {
                    // Keep the unreadable file for the user instead of overwriting it.
                    let _ = std::fs::copy(&path, path.with_extension("json.bad"));
                }
                Self::read(&backup).unwrap_or_default()
            }
        };
        settings.repaired()
    }

    pub fn save(&self) -> std::io::Result<()> {
        use std::io::Write;
        let path = Self::path().ok_or_else(|| std::io::Error::other("APPDATA unavailable"))?;
        let json = serde_json::to_vec_pretty(self)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(&json)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(temp, path)
    }
}

pub fn import_image(source: &std::path::Path) -> Option<String> {
    store_image(&std::fs::read(source).ok()?)
}

pub(crate) fn store_image(bytes: &[u8]) -> Option<String> {
    use std::io::Write;
    let dir = Settings::dir()?.join("images");
    std::fs::create_dir_all(&dir).ok()?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos();
    for i in 0..100 {
        let target = dir.join(format!("rtcl-{nonce}-{i}.png"));
        match std::fs::File::create_new(&target) {
            Ok(mut file) => {
                file.write_all(bytes).ok()?;
                return Some(target.to_string_lossy().into_owned());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return None,
        }
    }
    None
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
    fn layers_survive_a_share_code_without_their_image_paths() {
        let profile = Profile {
            layers: vec![Profile {
                dot: true,
                offset_x: 7,
                image_path: r"C:\b.png".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let decoded = Profile::from_share_code(&profile.to_share_code()).unwrap();
        assert_eq!(decoded.layers.len(), 1);
        assert_eq!(decoded.layers[0].offset_x, 7);
        assert!(decoded.layers[0].image_path.is_empty());
    }

    #[test]
    fn nested_and_extra_layers_are_dropped() {
        let inner = Profile {
            layers: vec![Profile::default()],
            ..Default::default()
        };
        let mut profile = Profile {
            layers: vec![inner; MAX_LAYERS + 3],
            ..Default::default()
        };
        profile.clamp();
        assert_eq!(profile.layers.len(), MAX_LAYERS);
        assert!(profile.layers.iter().all(|l| l.layers.is_empty()));
    }

    #[test]
    fn packs_round_trip_and_accept_code_lists() {
        let profiles = presets();
        let back = import_pack(&export_pack(&profiles).unwrap()).unwrap();
        assert_eq!(back, profiles);
        let codes = format!(
            "{}\nnot a code\n{}",
            profiles[0].to_share_code(),
            profiles[1].to_share_code()
        );
        assert_eq!(import_pack(&codes).unwrap().len(), 2);
        assert!(import_pack("hello").is_none());
    }

    #[test]
    fn local_rules_stay_local() {
        let p = Profile {
            application: "game.exe".into(),
            shortcut: Some(Hotkey::default_next()),
            ..Default::default()
        };
        let code = Profile::from_share_code(&p.to_share_code()).unwrap();
        let pack = import_pack(&export_pack(&[p]).unwrap()).unwrap();
        for item in [&code, &pack[0]] {
            assert!(item.application.is_empty());
            assert!(item.shortcut.is_none());
        }
    }
    #[test]
    fn png_pack_uses_bytes_not_paths() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icon.png");
        let mut item = Profile {
            image_path: path.display().to_string(),
            ..Default::default()
        };
        let json = export_pack(&[item.clone()]).unwrap();
        let packed: Pack = serde_json::from_str(&json).unwrap();
        let bytes = STANDARD
            .decode(packed.profiles[0].image_path.strip_prefix("png:").unwrap())
            .unwrap();
        assert_eq!(bytes, std::fs::read(path).unwrap());
        assert!(restore(&mut item, 2).is_none());
        restore(&mut item, 1).unwrap();
        assert!(item.image_path.is_empty());
    }
    #[test]
    fn pack_over_two_hundred_round_trips() {
        let p = vec![Profile::default(); 201];
        assert_eq!(import_pack(&export_pack(&p).unwrap()).unwrap(), p);
        assert!(export_pack(&vec![Profile::default(); MAX_PACK_PROFILES + 1]).is_err());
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
