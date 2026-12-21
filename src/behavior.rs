//! Transient overlay effects. Never modify the saved profile.
use crate::profile::{Profile, Settings};
use serde::{Deserialize, Serialize};
use std::time::Instant;
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::GetAsyncKeyState, WindowsAndMessaging::*},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub auto: bool,
    pub only: bool,
    pub cursor: bool,
    pub ads: bool,
    pub toggle: bool,
    pub delay: u32,
    pub restore: u32,
    pub spread: i32,
    pub attack: u32,
    pub recovery: u32,
    pub scale: bool,
    pub reference: i32,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            auto: false,
            only: false,
            cursor: false,
            ads: false,
            toggle: false,
            delay: 0,
            restore: 0,
            spread: 0,
            attack: 80,
            recovery: 150,
            scale: false,
            reference: 1080,
        }
    }
}
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Effects {
    pub index: Option<usize>,
    pub hidden: bool,
    pub aiming: bool,
    pub firing: bool,
    pub gap: i32,
    pub app: String,
}

#[derive(Default)]
pub struct Runtime {
    window: isize,
    app: String,
    last: Option<Instant>,
    right: bool,
    aim: bool,
    changed: Option<Instant>,
    hidden: bool,
    amount: f32,
}
fn foreground_name(window: isize) -> String {
    // SAFETY: query the executable name only. Close our process handle on every path.
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window as _, &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return String::new();
        }
        let mut path = [0u16; 1024];
        let mut n = path.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut n);
        CloseHandle(process);
        if ok == 0 {
            return String::new();
        }
        String::from_utf16_lossy(&path[..n as usize])
            .rsplit('\\')
            .next()
            .unwrap_or_default()
            .to_owned()
    }
}
pub fn interval(s: &Settings) -> u32 {
    let b = &s.behavior;
    if b.ads
        || b.spread > 0
        || s.profiles.iter().any(|p| {
            std::iter::once(p)
                .chain(&p.layers)
                .any(|l| !l.condition.is_empty())
        })
    {
        16
    } else if b.only || b.auto || b.cursor {
        100
    } else {
        0
    }
}
fn matched(s: &Settings, app: &str) -> Option<usize> {
    if app.is_empty() {
        return None;
    }
    s.profiles.iter().position(|p| {
        p.application
            .split(',')
            .any(|x| x.trim().eq_ignore_ascii_case(app))
    })
}
impl Runtime {
    pub fn sample(&mut self, s: &Settings) -> Effects {
        let b = &s.behavior;
        let window = unsafe { GetForegroundWindow() } as isize;
        let focus = window != self.window;
        if focus {
            *self = Self {
                window,
                app: if b.auto || b.only {
                    foreground_name(window)
                } else {
                    String::new()
                },
                ..Default::default()
            };
        }
        let found = matched(s, &self.app);
        let mut cursor = CURSORINFO {
            cbSize: std::mem::size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        let showing = b.cursor
            && unsafe { GetCursorInfo(&mut cursor) } != 0
            && cursor.flags & CURSOR_SHOWING != 0;
        let profile = if b.auto {
            found.map(|i| &s.profiles[i]).unwrap_or_else(|| s.current())
        } else {
            s.current()
        };
        let has = |condition: &str| {
            std::iter::once(profile)
                .chain(&profile.layers)
                .any(|p| p.condition == condition)
        };
        let right = (b.ads || has("Aim") || has("Hip")) && unsafe { GetAsyncKeyState(2) } < 0;
        let firing = (b.spread > 0 || has("Fire")) && unsafe { GetAsyncKeyState(1) } < 0;
        self.advance(b, focus, right, firing, Instant::now());
        Effects {
            index: if b.auto { found } else { None },
            hidden: showing || (b.only && found.is_none()) || (b.ads && self.hidden),
            aiming: self.aim,
            firing,
            gap: (self.amount * b.spread.clamp(0, 40) as f32).round() as i32,
            app: self.app.clone(),
        }
    }
    fn advance(&mut self, b: &Options, focus: bool, right: bool, firing: bool, now: Instant) {
        let dt = self
            .last
            .replace(now)
            .map_or(0., |old| now.duration_since(old).as_secs_f32() * 1000.);
        let aim = if b.toggle && b.ads {
            self.aim ^ (right && !self.right && !focus)
        } else {
            right
        };
        self.right = right;
        if self.aim != aim {
            self.changed = Some(now);
            self.aim = aim;
        }
        if self.changed.is_some_and(|t| {
            now.duration_since(t).as_millis() >= u128::from(if aim { b.delay } else { b.restore })
        }) {
            self.hidden = aim;
        }
        let duration = if firing { b.attack } else { b.recovery };
        let delta = dt / duration.max(1) as f32;
        self.amount = (self.amount + if firing { delta } else { -delta }).clamp(0., 1.);
    }
}
pub fn apply(p: &mut Profile, e: &Effects, b: &Options, height: i32) {
    let factor = if b.scale {
        (height as f32 / b.reference.clamp(720, 4320) as f32).clamp(0.25, 4.)
    } else {
        1.
    };
    fn part(p: &mut Profile, e: &Effects, f: f32) {
        p.disabled |= match p.condition.as_str() {
            "Aim" => !e.aiming,
            "Hip" => e.aiming,
            "Fire" => !e.firing,
            _ => false,
        };
        if p.expand {
            p.gap += (e.gap * p.spread_percent + 50) / 100;
        }
        let scale = |n: i32| (n as f32 * f).round() as i32;
        for n in [
            &mut p.length,
            &mut p.thickness,
            &mut p.radius,
            &mut p.circle_thickness,
            &mut p.dot_size,
            &mut p.outline_size,
            &mut p.image_size,
            &mut p.pixel_scale,
        ] {
            *n = scale(*n).max(1);
        }
        p.gap = scale(p.gap);
        p.blur = scale(p.blur);
    }
    part(p, e, factor);
    for l in &mut p.layers {
        part(l, e, factor);
        l.offset_x = (l.offset_x as f32 * factor).round() as i32;
        l.offset_y = (l.offset_y as f32 * factor).round() as i32;
    }
    p.clamp();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hold_delays_and_recovery() {
        let mut r = Runtime::default();
        let b = Options {
            ads: true,
            delay: 50,
            restore: 100,
            attack: 50,
            recovery: 100,
            ..Default::default()
        };
        let start = Instant::now();
        for (ms, down, hidden, amount) in [
            (0, true, false, 0.),
            (50, true, true, 1.),
            (100, false, true, 0.5),
            (200, false, false, 0.),
        ] {
            r.advance(
                &b,
                false,
                down,
                down,
                start + std::time::Duration::from_millis(ms),
            );
            assert_eq!(r.hidden, hidden);
            assert_eq!(r.amount, amount);
        }
    }
    #[test]
    fn toggle_uses_rising_edges() {
        let mut r = Runtime::default();
        let b = Options {
            ads: true,
            toggle: true,
            ..Default::default()
        };
        for (down, hidden) in [(true, true), (true, true), (false, true), (true, false)] {
            r.advance(&b, false, down, false, Instant::now());
            assert_eq!(r.hidden, hidden);
        }
    }
    #[test]
    fn polling_is_opt_in() {
        let mut s = Settings::default();
        s.profiles.push(Profile::default());
        assert_eq!(interval(&s), 0);
        s.behavior.auto = true;
        assert_eq!(interval(&s), 100);
        s.behavior.ads = true;
        assert_eq!(interval(&s), 16);
    }

    #[test]
    fn matches_exact_executable() {
        let mut s = Settings::default();
        s.profiles.push(Profile {
            application: "a.exe, B.exe".into(),
            ..Default::default()
        });
        assert_eq!(matched(&s, "b.EXE"), Some(0));
        assert_eq!(matched(&s, "ab.exe"), None);
        assert_eq!(matched(&s, ""), None);
    }
    #[test]
    fn effects_compose() {
        let mut p = Profile {
            gap: 4,
            layers: vec![Profile {
                condition: "Hip".into(),
                offset_x: 3,
                ..Default::default()
            }],
            ..Default::default()
        };
        apply(
            &mut p,
            &Effects {
                aiming: true,
                gap: 6,
                ..Default::default()
            },
            &Options {
                scale: true,
                ..Default::default()
            },
            2160,
        );
        assert_eq!(p.gap, 20);
        assert!(p.layers[0].disabled);
        assert_eq!(p.layers[0].offset_x, 6);
    }
}
