//! The profiles page: a gallery of saved crosshairs.

use eframe::egui::{self, Color32, Sense, Stroke, vec2};

use super::App;
use super::widgets::{card, display_font, heading, pal, pill};
use crate::profile::{Profile, export_pack, import_pack, presets};
use crate::{lock, render};

#[derive(Default)]
pub struct State {
    query: String,
    favorites: bool,
    folder: String,
    thumbs: Vec<Option<(Profile, egui::TextureHandle)>>,
    /// The profile whose Delete button is waiting for a second click.
    confirm: Option<usize>,
    /// A share code found on the clipboard, with the text it came from.
    clip: Option<(String, Profile)>,
    /// Clipboard text the user turned down, so the offer does not come back.
    dismissed: String,
    /// When the clipboard was last read (egui time, seconds).
    clip_checked: f64,
}

enum Op {
    Select(usize),
    Duplicate(usize),
    Delete(usize),
    Rename(usize, String),
    Organize(usize, bool, String),
    Share(usize),
    Add(Box<Profile>),
    Paste,
    AddClip,
    DismissClip,
    ExportAll,
    ImportFile,
}

const CARD_WIDTH: f32 = 168.0;
const THUMB_HEIGHT: f32 = 120.0;

/// Draws a crosshair texture centred in `rect`. Whole-number zoom keeps small crosshairs
/// crisp; big ones shrink to fit.
pub(super) fn draw_thumb(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: u8,
    texture: Option<&egui::TextureHandle>,
) {
    super::widgets::range_scene(painter, rect, radius);
    let Some(texture) = texture else { return };
    let natural = texture.resolution_vec2();
    let fit = (rect.height() - 8.0) / natural.y;
    let zoom = if fit >= 1.0 { fit.floor() } else { fit };
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let shown = egui::Rect::from_center_size(rect.center(), natural * zoom);
    painter.image(texture.id(), shown, uv, Color32::WHITE);
}

impl App {
    /// The cached thumbnail of profile `index`, once `refresh_thumbs` has run.
    pub(super) fn thumb(&self, index: usize) -> Option<&egui::TextureHandle> {
        self.profiles.thumbs.get(index)?.as_ref().map(|(_, t)| t)
    }

    pub(super) fn refresh_thumbs(&mut self, ctx: &egui::Context, profiles: &[Profile]) {
        let thumbs = &mut self.profiles.thumbs;
        thumbs.resize_with(profiles.len(), || None);
        for (slot, profile) in thumbs.iter_mut().zip(profiles) {
            if slot.as_ref().is_some_and(|(shown, _)| shown == profile) {
                continue;
            }
            let bitmap = render::render(profile);
            let color = egui::ColorImage::from_rgba_premultiplied([bitmap.size; 2], &bitmap.pixels);
            let options = if bitmap.size as f32 > CARD_WIDTH - 24.0 {
                egui::TextureOptions::LINEAR
            } else {
                egui::TextureOptions::NEAREST
            };
            *slot = Some((profile.clone(), ctx.load_texture("thumb", color, options)));
        }
    }

    pub(super) fn profiles_page(&mut self, ui: &mut egui::Ui) {
        let (profiles, selected) = {
            let state = lock(&self.shared);
            (state.settings.profiles.clone(), state.settings.selected)
        };
        self.refresh_thumbs(ui.ctx(), &profiles);
        self.watch_clipboard(ui);
        let mut ops = Vec::new();

        card(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new("Profiles")
                            .font(display_font(24.0))
                            .color(pal(ui).ink),
                    );
                    if !self.message.is_empty() {
                        ui.label(egui::RichText::new(&self.message).color(pal(ui).accent));
                    }
                    ui.add_space(10.0);
                    if let Some((_, found)) = &self.profiles.clip {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "The clipboard holds a crosshair code: \"{}\".",
                                    found.name
                                ))
                                .color(pal(ui).accent),
                            );
                            if ui.add(pill("Add it")).clicked() {
                                ops.push(Op::AddClip);
                            }
                            if ui.add(pill("Not now")).clicked() {
                                ops.push(Op::DismissClip);
                            }
                        });
                        ui.add_space(6.0);
                    }

                    // Fixed-size cards in rows; a wrapping layout would stretch them.
                    let gap = 14.0;
                    let columns = (((ui.available_width() + gap) / (CARD_WIDTH + gap)).floor()
                        as usize)
                        .max(1);
                    ui.spacing_mut().item_spacing = vec2(gap, gap);
                    ui.horizontal_wrapped(|ui|{
                        ui.add(egui::TextEdit::singleline(&mut self.profiles.query).hint_text("Search profiles").desired_width(180.));
                        ui.checkbox(&mut self.profiles.favorites,"Favorites only");
                        let folder=&mut self.profiles.folder;
                        egui::ComboBox::from_id_salt("folders").selected_text(if folder.is_empty(){"All folders"}else{folder.as_str()}).show_ui(ui,|ui|{
                            ui.selectable_value(folder,String::new(),"All folders");
                            for name in profiles.iter().map(|p|&p.folder).filter(|x|!x.is_empty()).collect::<std::collections::BTreeSet<_>>(){
                                ui.selectable_value(folder,name.clone(),name);
                            }
                        });
                    });
                    let query=self.profiles.query.trim().to_lowercase();
                    let filtered:Vec<_>=profiles.iter().enumerate().filter(|(_,p)|
                      (!self.profiles.favorites||p.favorite)&&(self.profiles.folder.is_empty()||self.profiles.folder==p.folder)&&p.name.to_lowercase().contains(&query)).collect();
                    if filtered.is_empty(){ui.weak("No profiles match these filters.");}
                    for chunk in filtered.chunks(columns) {
                        ui.horizontal(|ui| {
                            for &(i,profile) in chunk {
                                self.profile_card(
                                    ui,
                                    i,
                                    profile,
                                    selected == i,
                                    profiles.len() > 1,
                                    &mut ops,
                                );
                            }
                        });
                    }

                    heading(ui, "Add a profile");
                    ui.horizontal_wrapped(|ui| {
                        for preset in presets() {
                            if ui.add(pill(&preset.name)).clicked() {
                                ops.push(Op::Add(Box::new(preset)));
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.add(pill("Paste a code from the clipboard")).clicked() {
                            ops.push(Op::Paste);
                        }
                        if ui.add(pill("Import a file")).clicked() {
                            ops.push(Op::ImportFile);
                        }
                        if ui.add(pill("Export all to a file")).clicked() {
                            ops.push(Op::ExportAll);
                        }
                    });
                    ui.weak(
                        "Files include PNGs and layers. Codes omit PNGs. Application rules stay local.",
                    );
                });
        });

        self.apply(ui.ctx(), &profiles, ops);
    }

    fn profile_card(
        &mut self,
        ui: &mut egui::Ui,
        index: usize,
        profile: &Profile,
        selected: bool,
        can_delete: bool,
        ops: &mut Vec<Op>,
    ) {
        let colors = pal(ui);
        let stroke = if selected {
            Stroke::new(2.0, colors.accent)
        } else {
            Stroke::new(2.0, colors.background)
        };
        egui::Frame::new()
            .fill(colors.background)
            .stroke(stroke)
            .corner_radius(16)
            .inner_margin(12)
            .show(ui, |ui| {
                // The row this card sits in is left-to-right; stack the card's own content.
                ui.vertical(|ui| {
                    let inner = CARD_WIDTH - 24.0;
                    ui.set_width(inner);
                    let (mut favorite, mut folder) = (profile.favorite, profile.folder.clone());
                    ui.checkbox(&mut favorite, "Favorite");
                    ui.add(
                        egui::TextEdit::singleline(&mut folder)
                            .hint_text("Folder")
                            .desired_width(inner)
                            .char_limit(48),
                    );
                    if favorite != profile.favorite || folder != profile.folder {
                        ops.push(Op::Organize(index, favorite, folder));
                    }
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(inner, THUMB_HEIGHT), Sense::click());
                    let painter = ui.painter_at(rect);
                    draw_thumb(&painter, rect, 10, self.thumb(index));
                    if response
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                    {
                        ops.push(Op::Select(index));
                    }

                    let mut name = profile.name.clone();
                    let edit = egui::TextEdit::singleline(&mut name)
                        .frame(egui::Frame::NONE)
                        .font(display_font(15.0))
                        .desired_width(inner);
                    if ui.add(edit).changed() {
                        ops.push(Op::Rename(index, name));
                    }

                    let half = (inner - ui.spacing().item_spacing.x) / 2.0;
                    ui.horizontal(|ui| {
                        if ui.add_sized([half, 26.0], pill("Duplicate")).clicked() {
                            ops.push(Op::Duplicate(index));
                        }
                        let confirming = self.profiles.confirm == Some(index);
                        let label = if confirming { "Sure?" } else { "Delete" };
                        let text = egui::RichText::new(label).color(if confirming {
                            colors.danger
                        } else {
                            colors.ink
                        });
                        let button = egui::Button::new(text).corner_radius(super::widgets::PILL);
                        let clicked = ui
                            .add_enabled_ui(can_delete, |ui| ui.add_sized([half, 26.0], button))
                            .inner
                            .clicked();
                        if clicked {
                            if confirming {
                                ops.push(Op::Delete(index));
                            } else {
                                self.profiles.confirm = Some(index);
                            }
                        }
                    });
                    if ui.add_sized([inner, 26.0], pill("Copy code")).clicked() {
                        ops.push(Op::Share(index));
                    }
                });
            });
    }

    fn apply(&mut self, ctx: &egui::Context, profiles: &[Profile], ops: Vec<Op>) {
        for op in ops {
            // Any action other than typing a name cancels a pending delete.
            if !matches!(op, Op::Rename(..)) {
                self.profiles.confirm = None;
            }
            match op {
                Op::Select(i) => {
                    self.select(i);
                    self.message.clear();
                }
                Op::Duplicate(i) => {
                    let copy = Profile {
                        name: format!("{} copy", profiles[i].name),
                        application: String::new(),
                        shortcut: None,
                        ..profiles[i].clone()
                    };
                    self.push_profile(copy);
                    self.message = "Duplicated.".into();
                }
                Op::Add(profile) => {
                    self.push_profile(*profile);
                    self.message = "Profile added.".into();
                }
                Op::Delete(i) => {
                    {
                        let mut state = lock(&self.shared);
                        state.settings.profiles.remove(i);
                        let last = state.settings.profiles.len() - 1;

                        if i < state.settings.selected {
                            state.settings.selected -= 1;
                        }
                        state.settings.selected = state.settings.selected.min(last);
                        state.dirty = true;
                    }
                    self.history.stale = true;
                    self.overlay.refresh();
                    self.overlay.reload_hotkeys();
                    self.message = "Deleted.".into();
                }
                Op::Organize(i, favorite, folder) => {
                    let mut st = lock(&self.shared);
                    if let Some(p) = st.settings.profiles.get_mut(i) {
                        p.favorite = favorite;
                        p.folder = folder;
                        st.dirty = true;
                    }
                }
                Op::Rename(i, name) => {
                    let mut state = lock(&self.shared);
                    if let Some(profile) = state.settings.profiles.get_mut(i) {
                        profile.name = name;
                        state.dirty = true;
                    }
                }
                Op::Share(i) => {
                    let code = profiles[i].to_share_code();
                    // Our own code on the clipboard is not news.
                    self.profiles.dismissed = code.clone();
                    ctx.copy_text(code);
                    self.message = if std::iter::once(&profiles[i])
                        .chain(&profiles[i].layers)
                        .any(|p| !p.image_path.is_empty())
                    {
                        "Copied without PNGs. Export a file to include the images.".into()
                    } else {
                        format!("Copied code for {}.", profiles[i].name)
                    };
                }
                Op::AddClip => {
                    if let Some((text, found)) = self.profiles.clip.take() {
                        self.profiles.dismissed = text;
                        self.push_profile(found);
                        self.message = "Profile added from the clipboard.".into();
                    }
                }
                Op::DismissClip => {
                    if let Some((text, _)) = self.profiles.clip.take() {
                        self.profiles.dismissed = text;
                    }
                }
                Op::ExportAll => {
                    let file = rfd::FileDialog::new()
                        .add_filter("RTCL profiles", &["json"])
                        .set_file_name("rtcl-profiles.json")
                        .save_file();
                    if let Some(path) = file {
                        self.message = match export_pack(profiles)
                            .and_then(|json| std::fs::write(&path, json).map_err(|e| e.to_string()))
                        {
                            Ok(()) => format!("Saved {} profiles.", profiles.len()),
                            Err(error) => error,
                        };
                    }
                }
                Op::ImportFile => {
                    let file = rfd::FileDialog::new()
                        .add_filter("RTCL profiles", &["json", "txt"])
                        .pick_file();
                    if let Some(path) = file {
                        let found = std::fs::read_to_string(&path)
                            .ok()
                            .and_then(|text| import_pack(&text));
                        match found {
                            Some(list) => {
                                let count = list.len();
                                {
                                    let mut state=lock(&self.shared);
                                    state.settings.profiles.extend(list);
                                    state.settings.selected=state.settings.profiles.len()-1;
                                    state.dirty=true;
                                }
                                self.history.stale=true;
                                self.overlay.refresh();
                                self.message = format!("Imported {count} profiles.");
                            }
                            None => self.message = "Import failed. Check the format, PNGs and limits (64 MB, 1,000 profiles).".into(),
                        }
                    }
                }
                Op::Paste => {
                    let text = arboard::Clipboard::new()
                        .and_then(|mut c| c.get_text())
                        .unwrap_or_default();
                    self.profiles.clip = None;
                    self.profiles.dismissed = text.clone();
                    match Profile::from_share_code(&text) {
                        Some(profile) => {
                            self.push_profile(profile);
                            self.message = "Profile added from the clipboard.".into();
                        }
                        None => self.message = "The clipboard does not hold an RTCL code.".into(),
                    }
                }
            }
        }
    }

    /// Looks at the clipboard about once a second while this page is open and remembers a
    /// share code it finds.
    fn watch_clipboard(&mut self, ui: &egui::Ui) {
        let now = ui.input(|i| i.time);
        if now - self.profiles.clip_checked < 1.0 {
            return;
        }
        self.profiles.clip_checked = now;
        let text = arboard::Clipboard::new()
            .and_then(|mut c| c.get_text())
            .unwrap_or_default();
        let known = self.profiles.clip.as_ref().map(|(t, _)| t.as_str());
        if known == Some(text.as_str()) {
            return;
        }
        self.profiles.clip = if text == self.profiles.dismissed {
            None
        } else {
            Profile::from_share_code(&text).map(|p| (text, p))
        };
    }

    fn push_profile(&mut self, profile: Profile) {
        {
            let mut state = lock(&self.shared);
            state.settings.profiles.push(profile);
            state.settings.selected = state.settings.profiles.len() - 1;
            state.dirty = true;
        }
        self.history.stale = true;
        self.overlay.refresh();
    }
}
