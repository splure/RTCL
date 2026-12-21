use super::{
    App,
    widgets::{card, check, heading},
};
use crate::{lock, profile::Profile};
use eframe::egui::{self, Slider};
impl App {
    pub(super) fn behavior_page(&mut self, ui: &mut egui::Ui, p: &mut Profile) {
        let (old, e, exclusive, keys) = {
            let st = lock(&self.shared);
            (
                st.settings.behavior.clone(),
                st.effects.clone(),
                st.exclusive_fullscreen,
                st.hotkey_ok,
            )
        };
        let mut b = old.clone();
        card(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                controls(ui, p, &mut b, &e, exclusive, keys, &self.shared);
            })
        });
        if b != old {
            let mut state = lock(&self.shared);
            state.settings.behavior = b;
            state.dirty = true;
            drop(state);
            self.overlay.refresh();
        }
    }
}

fn controls(
    ui: &mut egui::Ui,
    p: &mut Profile,
    b: &mut crate::behavior::Options,
    e: &crate::behavior::Effects,
    exclusive: bool,
    keys: [bool; 6],
    shared: &crate::Shared,
) {
    heading(ui, "Profile shortcut");
    ui.horizontal_wrapped(|ui| {
        use crate::hotkey::{Hotkey, MOD_ALT, MOD_CONTROL, MOD_SHIFT};
        ui.label(&p.name);
        egui::ComboBox::from_id_salt("profile-key")
            .selected_text(p.shortcut.map_or_else(|| "None".into(), |k| k.label()))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut p.shortcut, None, "None");
                for mods in [
                    MOD_CONTROL | MOD_ALT,
                    MOD_CONTROL | MOD_SHIFT,
                    MOD_ALT | MOD_SHIFT,
                ] {
                    for vk in (0x31..=0x39).chain(0x41..=0x5a).chain(0x70..=0x7b) {
                        let k = Hotkey { mods, vk };
                        ui.selectable_value(&mut p.shortcut, Some(k), k.label());
                    }
                }
            });
        let st = lock(shared);
        if st.shortcut_status.get(st.settings.selected) == Some(&false) {
            ui.colored_label(
                egui::Color32::LIGHT_RED,
                "Shortcut unavailable. Choose another.",
            );
        }
    });
    ui.separator();
    heading(ui, "Application rules");
    ui.label(format!("Executables for {}", p.name));
    ui.add(
        egui::TextEdit::singleline(&mut p.application)
            .hint_text("game.exe, another.exe")
            .desired_width(360.),
    );
    ui.weak("The first match wins. Switch away to restore your manual selection.");
    check(ui, &mut b.auto, "Switch profiles automatically");
    check(ui, &mut b.only, "Show only in listed applications");
    check(ui, &mut b.cursor, "Hide when the Windows cursor is visible");
    ui.separator();
    heading(ui, "Right mouse button");
    check(ui, &mut b.ads, "Hide while aiming");
    ui.add_enabled_ui(b.ads, |ui| {
        check(
            ui,
            &mut b.toggle,
            "Toggle with each press instead of holding",
        );
        ui.add(
            Slider::new(&mut b.delay, 0..=1000)
                .text("Hide delay")
                .suffix(" ms"),
        );
        ui.add(
            Slider::new(&mut b.restore, 0..=1000)
                .text("Restore delay")
                .suffix(" ms"),
        );
    });
    ui.weak("Global hide overrides layer rules. Leave it off to show an Aim layer.");
    ui.separator();
    heading(ui, "Left mouse button");
    ui.add(
        Slider::new(&mut b.spread, 0..=40)
            .text("Extra gap")
            .suffix(" px"),
    );
    ui.add_enabled_ui(b.spread > 0, |ui| {
        ui.add(
            Slider::new(&mut b.attack, 10..=1000)
                .text("Expansion")
                .suffix(" ms"),
        );
        ui.add(
            Slider::new(&mut b.recovery, 10..=1000)
                .text("Recovery")
                .suffix(" ms"),
        );
    });
    ui.weak("Mouse buttons are sampled globally. Use the application list to limit visibility.");
    ui.separator();
    heading(ui, "Display");
    check(ui, &mut b.scale, "Scale to monitor height");
    ui.add_enabled_ui(b.scale, |ui| {
        ui.add(
            Slider::new(&mut b.reference, 720..=4320)
                .text("Reference height")
                .suffix(" px"),
        );
    });
    ui.separator();
    heading(ui, "Diagnostics");
    ui.label(if exclusive {
        "Exclusive fullscreen detected. Try borderless mode."
    } else {
        "No exclusive fullscreen detected."
    });
    ui.label(format!(
        "{} shortcut groups unavailable   |   Extra gap {} px",
        keys.iter().filter(|v| !**v).count(),
        e.gap
    ));
    if b.only || b.auto {
        ui.label(format!(
            "Foreground app   {}",
            if e.app.is_empty() { "Unknown" } else { &e.app }
        ));
    }
    if ui.button("Reset global behavior").clicked() {
        *b = Default::default();
    }
}
