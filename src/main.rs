#![windows_subsystem = "windows"]

mod behavior;
mod hotkey;
mod overlay;
mod profile;
mod render;
mod shapes;
mod startup;
mod ui;

use std::sync::{Arc, Mutex, MutexGuard};

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_OK, MessageBoxW};

/// State shared by the settings window and the overlay thread.
pub struct State {
    pub settings: profile::Settings,
    pub dirty: bool,
    pub save_error: Option<String>,
    pub effects: behavior::Effects,
    /// Whether each global hotkey could be registered: show/hide, next profile, previous
    /// profile, hold to hide, jump keys and nudge keys.
    pub shortcut_status: Vec<bool>,
    pub hotkey_ok: [bool; 6],
    /// True while the hold-to-hide key is down. Never saved.
    pub temp_hidden: bool,
    /// Windows reports a game in exclusive fullscreen, which hides every overlay.
    pub exclusive_fullscreen: bool,
}

pub type Shared = Arc<Mutex<State>>;

pub fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn main() -> eframe::Result {
    // Must happen before any window exists, or Windows rescales and blurs the overlay.
    // SAFETY: plain Win32 calls with valid, NUL-terminated strings.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        CreateMutexW(std::ptr::null(), 1, wide("RTCL.SingleInstance").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let text = wide("RTCL is already running. Look for it in the system tray.");
            MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                wide("RTCL").as_ptr(),
                MB_OK,
            );
            return Ok(());
        }
    }

    let shared: Shared = Arc::new(Mutex::new(State {
        settings: profile::Settings::load(),
        dirty: false,
        save_error: None,
        effects: Default::default(),
        shortcut_status: Vec::new(),
        hotkey_ok: [true; 6],
        temp_hidden: false,
        exclusive_fullscreen: false,
    }));
    let start_hidden = std::env::args().any(|a| a == "--hidden");
    ui::run(shared, start_hidden)
}

fn persist(shared: &Shared, force: bool) {
    static WRITER: Mutex<()> = Mutex::new(());
    let _writer = WRITER.lock().unwrap_or_else(|e| e.into_inner());
    let snapshot = {
        let mut state = lock(shared);
        if !std::mem::take(&mut state.dirty) && !force {
            return;
        }
        state.settings.clone()
    };
    let error = snapshot.save().err().map(|e| e.to_string());
    let mut state = lock(shared);
    state.dirty |= error.is_some();
    state.save_error = error;
}
