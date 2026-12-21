//! Global hotkey definitions and conversion from egui key presses.

use eframe::egui::{Key, Modifiers};
use serde::{Deserialize, Serialize};

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

impl Hotkey {
    pub fn default_toggle() -> Self {
        Self {
            mods: MOD_CONTROL | MOD_ALT,
            vk: u32::from(b'X'),
        }
    }

    pub fn default_next() -> Self {
        Self {
            mods: MOD_CONTROL | MOD_ALT,
            vk: u32::from(b'C'),
        }
    }

    pub fn default_prev() -> Self {
        Self {
            mods: MOD_CONTROL | MOD_ALT,
            vk: u32::from(b'Z'),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.mods & !(MOD_ALT | MOD_CONTROL | MOD_SHIFT) == 0 && vk_name(self.vk).is_some()
    }

    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.mods & MOD_CONTROL != 0 {
            parts.push("Ctrl".to_owned());
        }
        if self.mods & MOD_ALT != 0 {
            parts.push("Alt".to_owned());
        }
        if self.mods & MOD_SHIFT != 0 {
            parts.push("Shift".to_owned());
        }
        parts.push(vk_name(self.vk).unwrap_or_else(|| "?".into()));
        parts.join("+")
    }

    /// Builds a hotkey from a key press. Plain keys are refused, so typing never triggers it.
    pub fn from_press(key: Key, modifiers: Modifiers) -> Result<Self, &'static str> {
        let vk = vk_for(key).ok_or("That key can't be used as a hotkey.")?;
        let mut mods = 0;
        if modifiers.ctrl {
            mods |= MOD_CONTROL;
        }
        if modifiers.alt {
            mods |= MOD_ALT;
        }
        if modifiers.shift {
            mods |= MOD_SHIFT;
        }
        let function_key = (0x70..=0x7B).contains(&vk);
        if mods == 0 && !function_key {
            return Err("Hold Ctrl, Alt or Shift with the key.");
        }
        Ok(Self { mods, vk })
    }
}

/// A combination that no other program has taken right now, for the "try this instead" hint.
/// Each candidate is registered and released again at once.
pub fn suggest(taken: &[Hotkey]) -> Option<Hotkey> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
    };
    let letters = b"VBNMGHJKLQWERTYUIOP";
    let candidates = letters
        .iter()
        .map(|&c| (MOD_CONTROL | MOD_ALT, u32::from(c)))
        .chain((0x70..=0x7B).map(|f| (MOD_CONTROL | MOD_SHIFT, f)))
        .chain((0x70..=0x7B).map(|f| (MOD_CONTROL | MOD_ALT, f)));
    for (mods, vk) in candidates {
        let key = Hotkey { mods, vk };
        if taken.contains(&key) {
            continue;
        }
        // SAFETY: a thread-level hotkey (no window) that is dropped again straight away.
        let free = unsafe {
            let ok = RegisterHotKey(std::ptr::null_mut(), 0x7F00, mods | MOD_NOREPEAT, vk) != 0;
            if ok {
                UnregisterHotKey(std::ptr::null_mut(), 0x7F00);
            }
            ok
        };
        if free {
            return Some(key);
        }
    }
    None
}

fn vk_for(key: Key) -> Option<u32> {
    let name = key.name();
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(u32::from(c.to_ascii_uppercase())); // VK codes for 0-9 and A-Z are their ASCII codes
    }
    if let Some(n) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
        && (1..=12).contains(&n)
    {
        return Some(0x70 + n - 1);
    }
    Some(match key {
        Key::ArrowLeft => 0x25,
        Key::ArrowUp => 0x26,
        Key::ArrowRight => 0x27,
        Key::ArrowDown => 0x28,
        Key::Insert => 0x2D,
        Key::Delete => 0x2E,
        Key::Home => 0x24,
        Key::End => 0x23,
        Key::PageUp => 0x21,
        Key::PageDown => 0x22,
        Key::Space => 0x20,
        _ => return None,
    })
}

fn vk_name(vk: u32) -> Option<String> {
    Some(match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk)?.to_string(),
        0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x20 => "Space".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_read_naturally() {
        assert_eq!(Hotkey::default_toggle().label(), "Ctrl+Alt+X");
        assert_eq!(
            Hotkey {
                mods: MOD_SHIFT,
                vk: 0x7A
            }
            .label(),
            "Shift+F11"
        );
    }

    #[test]
    fn presses_need_a_modifier_unless_function_keys() {
        assert!(Hotkey::from_press(Key::A, Modifiers::NONE).is_err());
        assert!(Hotkey::from_press(Key::F5, Modifiers::NONE).is_ok());
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            Hotkey::from_press(Key::Num7, ctrl).unwrap().label(),
            "Ctrl+7"
        );
        assert!(Hotkey::from_press(Key::Escape, ctrl).is_err());
    }
}
