//! Win32 thread that owns the click-through overlay, the hotkeys and the tray icon.
//! It never depends on the settings window, so it keeps working while that is hidden.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc;
use std::thread;

use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::hotkey::{MOD_ALT, MOD_CONTROL};
use crate::profile::Profile;
use crate::render::{render, render_cached};
use crate::{Shared, lock, wide};

pub const WM_REFRESH: u32 = WM_APP + 1;
const WM_TOGGLE: u32 = WM_APP + 2;
const WM_SHOW_SETTINGS: u32 = WM_APP + 3;
const WM_QUIT_APP: u32 = WM_APP + 4;
const WM_HOTKEYS: u32 = WM_APP + 5;
const WM_REASSERT: u32 = WM_APP + 6;
const HOTKEY_TOGGLE: usize = 1;
const HOTKEY_NEXT: usize = 2;
const HOTKEY_PREV: usize = 3;
const HOTKEY_HOLD: usize = 4;
/// Ctrl+Alt+1 to 9.
const HOTKEY_PROFILE: usize = 100;
const HOTKEY_JUMP: usize = 10;
/// Ctrl+Alt+Left, Right, Up, Down.
const HOTKEY_NUDGE: usize = 20;
const NUDGE_KEYS: [(u32, i32, i32); 4] = [(0x25, -1, 0), (0x27, 1, 0), (0x26, 0, -1), (0x28, 0, 1)];
const TIMER_HOUSEKEEPING: usize = 1;
const TIMER_EFFECTS: usize = 3;
const TIMER_HOLD: usize = 2;
/// QUNS_RUNNING_D3D_FULL_SCREEN: a game owns the screen in exclusive mode.
const EXCLUSIVE_FULLSCREEN: i32 = 3;
/// The overlay window, for the foreground event callback that has no other way to find it.
static OVERLAY_WINDOW: AtomicIsize = AtomicIsize::new(0);

pub struct Monitor {
    pub device: String,
    pub rect: RECT,
    pub primary: bool,
}

pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn add(handle: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        // SAFETY: `list` is the Vec passed to EnumDisplayMonitors below, alive for the whole call.
        unsafe {
            let mut info: MONITORINFOEXW = zeroed();
            info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(handle, &mut info as *mut _ as *mut MONITORINFO) != 0 {
                let len = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                (*(list as *mut Vec<Monitor>)).push(Monitor {
                    device: String::from_utf16_lossy(&info.szDevice[..len]),
                    rect: info.monitorInfo.rcMonitor,
                    primary: info.monitorInfo.dwFlags & 1 != 0, // MONITORINFOF_PRIMARY
                });
            }
        }
        1
    }
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), &mut list as *mut _ as LPARAM) };
    list
}

/// The chosen monitor, or the primary one if it was unplugged.
pub fn pick<'a>(monitors: &'a [Monitor], device: &str) -> Option<&'a Monitor> {
    monitors
        .iter()
        .find(|m| m.device == device)
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())
}

/// Handle used by the settings window to talk to this thread.
#[derive(Clone, Copy)]
pub struct Overlay {
    hwnd: isize,
}

impl Overlay {
    fn post(&self, message: u32) {
        // SAFETY: posting to a window handle is safe from any thread.
        unsafe { PostMessageW(self.hwnd as HWND, message, 0, 0) };
    }

    pub fn refresh(&self) {
        self.post(WM_REFRESH);
    }

    pub fn toggle(&self) {
        self.post(WM_TOGGLE);
    }

    /// Registers the hotkeys saved in the settings again, after they changed.
    pub fn reload_hotkeys(&self) {
        self.post(WM_HOTKEYS);
    }

    /// Saves and exits the whole app.
    pub fn quit(&self) {
        self.post(WM_QUIT_APP);
    }
}

/// Registers every hotkey from the settings and records which groups worked.
fn register_hotkeys(hwnd: HWND, shared: &Shared) {
    let mut state = lock(shared);
    let settings = &state.settings;
    let mut wanted: Vec<(usize, Option<crate::hotkey::Hotkey>)> = vec![
        (HOTKEY_TOGGLE, Some(settings.toggle_key)),
        (HOTKEY_NEXT, Some(settings.next_key)),
        (HOTKEY_PREV, Some(settings.prev_key)),
        (HOTKEY_HOLD, settings.hold_key),
    ];
    let group =
        |on: bool, first: usize, keys: &[u32]| -> Vec<(usize, Option<crate::hotkey::Hotkey>)> {
            keys.iter()
                .enumerate()
                .map(|(n, vk)| {
                    let key = crate::hotkey::Hotkey {
                        mods: MOD_CONTROL | MOD_ALT,
                        vk: *vk,
                    };
                    (first + n, on.then_some(key))
                })
                .collect()
        };
    let jump = group(
        settings.jump_keys,
        HOTKEY_JUMP,
        &(0x31..=0x39).collect::<Vec<_>>(),
    );
    let nudge = group(settings.nudge_keys, HOTKEY_NUDGE, &NUDGE_KEYS.map(|k| k.0));
    wanted.extend(jump);
    wanted.extend(nudge);

    let mut status = vec![true; settings.profiles.len()];
    for (i, p) in settings.profiles.iter().enumerate() {
        if p.shortcut.is_some() {
            if i < 0xbfff - HOTKEY_PROFILE {
                wanted.push((HOTKEY_PROFILE + i, p.shortcut));
            } else {
                status[i] = false;
            }
        }
    }
    // Remove old bindings before reassigning IDs after a deletion or swap.
    for id in (1..=4).chain(10..=23).chain(
        HOTKEY_PROFILE..HOTKEY_PROFILE + state.shortcut_status.len().min(0xbfff - HOTKEY_PROFILE),
    ) {
        unsafe {
            UnregisterHotKey(hwnd, id as i32);
        }
    }
    let mut ok = [true; 6];
    for (id, key) in wanted {
        // SAFETY: our own window; unregistering an id that is not registered is harmless.
        let registered = unsafe {
            key.is_none_or(|k| RegisterHotKey(hwnd, id as i32, k.mods | MOD_NOREPEAT, k.vk) != 0)
        };
        if id >= HOTKEY_PROFILE {
            status[id - HOTKEY_PROFILE] = registered;
            continue;
        }
        let slot = match id {
            HOTKEY_TOGGLE..=HOTKEY_HOLD => id - 1,
            HOTKEY_JUMP.. if id < HOTKEY_NUDGE => 4,
            _ => 5,
        };
        ok[slot] &= registered;
    }
    state.shortcut_status = status;
    state.hotkey_ok = ok;
}

/// Runs the action behind a hotkey. Returns true if the picture has to be redrawn.
fn on_hotkey(hwnd: HWND, shared: &Shared, id: usize) -> bool {
    let mut state = lock(shared);
    match id {
        HOTKEY_TOGGLE => state.settings.hidden = !state.settings.hidden,
        HOTKEY_NEXT | HOTKEY_PREV => {
            let count = state.settings.profiles.len();
            let step = if id == HOTKEY_NEXT { 1 } else { count - 1 };
            state.settings.selected = (state.settings.selected + step) % count;
        }
        HOTKEY_HOLD => {
            if state.temp_hidden {
                return false;
            }
            state.temp_hidden = true;
            // SAFETY: our own window; the timer watches for the key being let go.
            unsafe { SetTimer(hwnd, TIMER_HOLD, 30, None) };
            return true;
        }
        HOTKEY_JUMP..HOTKEY_NUDGE | HOTKEY_PROFILE.. => {
            let wanted = id
                - if id >= HOTKEY_PROFILE {
                    HOTKEY_PROFILE
                } else {
                    HOTKEY_JUMP
                };
            if wanted >= state.settings.profiles.len() || wanted == state.settings.selected {
                return false;
            }
            state.settings.selected = wanted;
        }
        _ => {
            let Some(&(_, dx, dy)) = NUDGE_KEYS.get(id.wrapping_sub(HOTKEY_NUDGE)) else {
                return false;
            };
            let at = state
                .effects
                .index
                .filter(|&i| i < state.settings.profiles.len())
                .unwrap_or(state.settings.selected);
            let profile = &mut state.settings.profiles[at];
            profile.offset_x = (profile.offset_x + dx).clamp(-500, 500);
            profile.offset_y = (profile.offset_y + dy).clamp(-500, 500);
        }
    }
    state.dirty = true;
    true
}

/// Ends hold-to-hide once its key is up. Returns true if the crosshair came back.
fn check_hold(hwnd: HWND, shared: &Shared) -> bool {
    let mut state = lock(shared);
    let Some(key) = state.settings.hold_key else {
        state.temp_hidden = false;
        // SAFETY: our own window and timer.
        unsafe { KillTimer(hwnd, TIMER_HOLD) };
        return true;
    };
    // SAFETY: reads the state of the one key the user chose as the hold hotkey.
    let down = unsafe { GetAsyncKeyState(key.vk as i32) } as u16 & 0x8000 != 0;
    if down {
        return false;
    }
    state.temp_hidden = false;
    // SAFETY: our own window and timer.
    unsafe { KillTimer(hwnd, TIMER_HOLD) };
    true
}

/// Asks Windows whether a game is in exclusive fullscreen. This is a shell status that
/// does not look at any game window or process.
fn exclusive_fullscreen() -> bool {
    let mut status = 0;
    // SAFETY: plain query with a valid out pointer.
    unsafe { SHQueryUserNotificationState(&mut status) >= 0 && status == EXCLUSIVE_FULLSCREEN }
}

/// Windows calls this when another window comes to the front. It only posts a message to
/// our own window, so the overlay goes back on top.
unsafe extern "system" fn on_foreground(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let overlay = OVERLAY_WINDOW.load(Ordering::Relaxed);
    if overlay != 0 {
        // SAFETY: posting to a window handle is safe from any thread.
        unsafe { PostMessageW(overlay as HWND, WM_REASSERT, 0, 0) };
    }
}

fn raise(hwnd: HWND) {
    // SAFETY: our own window.
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn spawn(shared: Shared, ctx: egui::Context, settings_window: isize) -> Overlay {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || run(shared, ctx, settings_window as HWND, send));
    receive.recv().expect("overlay thread failed to start")
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: forwarding the arguments Windows gave us.
    unsafe {
        if msg == WM_DISPLAYCHANGE {
            PostMessageW(hwnd, WM_REFRESH, 0, 0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn run(shared: Shared, ctx: egui::Context, settings_window: HWND, ready: mpsc::Sender<Overlay>) {
    // SAFETY: all handles are created and used on this thread only.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("RTCLOverlay");
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("RTCL overlay").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        assert!(!hwnd.is_null(), "could not create the overlay window");

        register_hotkeys(hwnd, &shared);
        let tray = build_tray(hwnd);
        OVERLAY_WINDOW.store(hwnd as isize, Ordering::Relaxed);
        // Out of context: Windows calls us back on this thread, nothing is injected anywhere.
        let hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        SetTimer(hwnd, TIMER_HOUSEKEEPING, 1000, None);
        let _ = ready.send(Overlay {
            hwnd: hwnd as isize,
        });
        let mut runtime = crate::behavior::Runtime::default();
        let mut period = 0;
        let mut options = crate::behavior::Options::default();
        let mut update = |runtime: &mut crate::behavior::Runtime, reset: bool| {
            let mut state = lock(&shared);
            if reset {
                let next = crate::behavior::interval(&state.settings);
                if next != period || options != state.settings.behavior {
                    options = state.settings.behavior.clone();
                    KillTimer(hwnd, TIMER_EFFECTS);
                    if next != 0 {
                        SetTimer(hwnd, TIMER_EFFECTS, next, None);
                    }
                    period = next;
                    *runtime = Default::default();
                }
            }
            let effects = if period == 0 {
                Default::default()
            } else {
                runtime.sample(&state.settings)
            };
            if effects == state.effects {
                return false;
            }
            state.effects = effects;
            true
        };
        update(&mut runtime, true);
        draw(hwnd, &shared);

        let mut ticks = 0u32;
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let command = match msg.message {
                WM_HOTKEY => {
                    if on_hotkey(hwnd, &shared, msg.wParam) {
                        WM_REFRESH
                    } else {
                        continue;
                    }
                }
                other => other,
            };
            match command {
                WM_TIMER if msg.hwnd == hwnd && msg.wParam == TIMER_EFFECTS => {
                    if update(&mut runtime, false) {
                        draw(hwnd, &shared);
                    }
                }
                WM_REFRESH if msg.hwnd == hwnd => {
                    update(&mut runtime, true);
                    draw(hwnd, &shared);
                    ctx.request_repaint();
                }
                WM_TOGGLE if msg.hwnd == hwnd => {
                    {
                        let mut state = lock(&shared);
                        state.settings.hidden = !state.settings.hidden;
                        state.dirty = true;
                    }
                    draw(hwnd, &shared);
                    ctx.request_repaint();
                }
                WM_HOTKEYS if msg.hwnd == hwnd => {
                    register_hotkeys(hwnd, &shared);
                    ctx.request_repaint();
                }
                WM_SHOW_SETTINGS if msg.hwnd == hwnd => {
                    ShowWindow(settings_window, SW_SHOW);
                    ShowWindow(settings_window, SW_RESTORE);
                    SetForegroundWindow(settings_window);
                    ctx.request_repaint();
                }
                WM_REASSERT if msg.hwnd == hwnd => raise(hwnd),
                WM_QUIT_APP if msg.hwnd == hwnd => break,
                WM_TIMER if msg.hwnd == hwnd && msg.wParam == TIMER_HOLD => {
                    if check_hold(hwnd, &shared) {
                        draw(hwnd, &shared);
                        ctx.request_repaint();
                    }
                }
                WM_TIMER if msg.hwnd == hwnd => {
                    ticks = ticks.wrapping_add(1);
                    // The foreground hook does the real work; this only catches a missed event.
                    if ticks.is_multiple_of(10) {
                        raise(hwnd);
                    }
                    let exclusive = exclusive_fullscreen();
                    let mut state = lock(&shared);
                    if state.exclusive_fullscreen != exclusive {
                        state.exclusive_fullscreen = exclusive;
                        if let Some(tray) = &tray {
                            let text = if exclusive {
                                "RTCL: a game is in exclusive fullscreen, so the crosshair may be hidden. Switch the game to borderless."
                            } else {
                                "RTCL"
                            };
                            let _ = tray.set_tooltip(Some(text));
                        }
                        ctx.request_repaint();
                    }
                    let retry = state.save_error.is_some();
                    drop(state);
                    crate::persist(&shared, false);
                    if retry || lock(&shared).save_error.is_some() {
                        ctx.request_repaint();
                    }
                }
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
        crate::persist(&shared, true);
        drop(tray); // removes the icon before the process ends
        std::process::exit(0);
    }
}

fn build_tray(hwnd: HWND) -> Option<tray_icon::TrayIcon> {
    let menu = Menu::new();
    let show = MenuItem::new("Settings", true, None);
    let toggle = MenuItem::new("Show / hide crosshair", true, None);
    let exit = MenuItem::new("Exit", true, None);
    menu.append_items(&[&show, &toggle, &exit]).ok()?;

    let target = hwnd as isize;
    // SAFETY: posting to a window handle is safe from any thread.
    let post = move |message| unsafe {
        PostMessageW(target as HWND, message, 0, 0);
    };
    let (show_id, toggle_id, exit_id) = (show.id().clone(), toggle.id().clone(), exit.id().clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if event.id == show_id {
            post(WM_SHOW_SETTINGS);
        } else if event.id == toggle_id {
            post(WM_TOGGLE);
        } else if event.id == exit_id {
            post(WM_QUIT_APP);
        }
    })));
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::DoubleClick {
            button: MouseButton::Left,
            ..
        } = event
        {
            post(WM_SHOW_SETTINGS);
        }
    }));

    let icon = render(&Profile {
        gap: 3,
        length: 9,
        thickness: 4,
        ..Default::default()
    });
    let size = icon.size as u32;
    TrayIconBuilder::new()
        .with_tooltip("RTCL")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(Icon::from_rgba(icon.pixels, size, size).ok()?)
        .build()
        .ok()
}

/// Renders the current profile and places it on the monitor in physical pixels.
fn draw(hwnd: HWND, shared: &Shared) {
    let (mut profile, device, visible, effects, behavior) = {
        let state = lock(shared);
        (
            state
                .effects
                .index
                .and_then(|i| state.settings.profiles.get(i))
                .unwrap_or_else(|| state.settings.current())
                .clone(),
            state.settings.monitor.clone(),
            !(state.settings.hidden || state.temp_hidden || state.effects.hidden),
            state.effects.clone(),
            state.settings.behavior.clone(),
        )
    };
    // SAFETY: GDI objects are created, used and released within this function.
    unsafe {
        if !visible {
            ShowWindow(hwnd, SW_HIDE);
            return;
        }
        let all = monitors();
        let Some(monitor) = pick(&all, &device) else {
            return;
        };
        crate::behavior::apply(
            &mut profile,
            &effects,
            &behavior,
            monitor.rect.bottom - monitor.rect.top,
        );
        let bitmap = render_cached(&profile);
        let size = bitmap.size as i32;

        let screen = GetDC(null_mut());
        let memory = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size; // top-down
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !dib.is_null() {
            let target = std::slice::from_raw_parts_mut(bits as *mut u8, bitmap.pixels.len());
            let (target, _) = target.as_chunks_mut::<4>();
            for (out, p) in target.iter_mut().zip(bitmap.pixels.as_chunks::<4>().0) {
                out.copy_from_slice(&[p[2], p[1], p[0], p[3]]); // BGRA
            }
            let old = SelectObject(memory, dib);
            let r = monitor.rect;
            let position = POINT {
                x: r.left + (r.right - r.left) / 2 - size / 2 + profile.offset_x,
                y: r.top + (r.bottom - r.top) / 2 - size / 2 + profile.offset_y,
            };
            let extent = SIZE { cx: size, cy: size };
            let origin = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd, screen, &position, &extent, memory, &origin, 0, &blend, ULW_ALPHA,
            );
            SelectObject(memory, old);
            DeleteObject(dib);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        DeleteDC(memory);
        ReleaseDC(null_mut(), screen);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_key_tracks_profile_after_deletion() {
        let mut settings = crate::profile::Settings {
            profiles: crate::profile::presets(),
            ..Default::default()
        };
        settings.profiles[2].shortcut = Some(crate::hotkey::Hotkey::default_next());
        let target = settings.profiles[2].clone();
        settings.profiles.remove(0);
        let shared = std::sync::Arc::new(std::sync::Mutex::new(crate::State {
            settings,
            dirty: false,
            save_error: None,
            effects: Default::default(),
            shortcut_status: vec![],
            hotkey_ok: [true; 6],
            temp_hidden: false,
            exclusive_fullscreen: false,
        }));
        let i = lock(&shared)
            .settings
            .profiles
            .iter()
            .position(|p| p.shortcut.is_some())
            .unwrap();
        assert!(on_hotkey(null_mut(), &shared, HOTKEY_PROFILE + i));
        assert_eq!(lock(&shared).settings.current(), &target);
    }
}
