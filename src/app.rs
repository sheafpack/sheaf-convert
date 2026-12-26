//! The window: add files and folders, check each item's names and licence,
//! convert.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use eframe::egui::{self, Color32, RichText};

use crate::convert::{self, Done};
use crate::licence::{COMMON, Choice, LicenceEdit, Uses, check_spdx};
use crate::reference::{self, Reference};
use crate::source::{self, Input, Item, Kind, StrongsRef, TempDir};

pub enum Status {
    Ready,
    Waiting,
    Converting,
    Done(Done),
    Failed(String),
}

pub struct Row {
    pub item: Item,
    pub selected: bool,
    pub status: Status,
}

pub struct ConvertApp {
    pub rows: Vec<Row>,
    /// The folder new files are saved in.
    pub out_dir: String,
    pub replace: bool,
    /// Problems with what was added, shown until dismissed.
    pub notices: Vec<String>,
    /// Good news (a copy saved), shown until dismissed.
    pub messages: Vec<String>,
    /// The "or type a path" box.
    pub path_entry: String,
    libraries: Vec<PathBuf>,
    /// Bibles to check new Bibles' verse numbering against: those Barley
    /// installed, and any the user chose.
    pub references: Vec<Reference>,
    temps: Vec<TempDir>,
    worker: Option<mpsc::Receiver<(usize, Status)>>,
    /// The phone layout (Android): files come through the system's picker,
    /// and converted ones leave through Barley or "Save a copy".
    pub phone: bool,
    /// Android: the space the system bars and the keyboard take (top,
    /// right, bottom, left), and the system's dark mode.
    insets: [f32; 4],
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    dark: Option<bool>,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    last_check: f64,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    typing: bool,
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    typing_started: bool,
    /// Done items' "Send to Barley" and "Save a copy", for tests on a
    /// computer, where there is no Android to ask.
    pub sent: Vec<PathBuf>,
    /// Where Bibles from packs chosen for the verse check are installed.
    pub pack_dir: Option<PathBuf>,
}

impl Default for ConvertApp {
    fn default() -> Self {
        Self::new()
    }
}

/// Fonts and sizes: the bundled Noto fonts (OFL), slightly larger text than egui's default.
pub fn setup(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    fonts.font_data.insert("noto".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/NotoSans-Regular.ttf"))));
    fonts.font_data.insert("noto-hebrew".into(), Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/NotoSansHebrew-Regular.ttf"))));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.insert(family, vec!["noto".into(), "noto-hebrew".into()]);
    }
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        use egui::{FontFamily::Proportional, FontId, TextStyle};
        s.text_styles = [
            (TextStyle::Heading, FontId::new(24.0, Proportional)),
            (TextStyle::Body, FontId::new(15.0, Proportional)),
            (TextStyle::Button, FontId::new(15.0, Proportional)),
            (TextStyle::Small, FontId::new(12.5, Proportional)),
            (TextStyle::Monospace, FontId::new(14.0, egui::FontFamily::Monospace)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 4.0);
        // tall enough for a text field, so labels beside one line up with its text
        s.spacing.interact_size.y = 28.0;
    });
}

const RED: Color32 = Color32::from_rgb(0xd0, 0x3a, 0x3a);
const GREEN: Color32 = Color32::from_rgb(0x2e, 0x9a, 0x4f);

fn red(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0xff, 0x80, 0x80) } else { RED }
}

fn orange(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0xff, 0xb0, 0x5a) } else { Color32::from_rgb(0xb0, 0x5a, 0x00) }
}

fn green(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0x7e, 0xd6, 0x95) } else { GREEN }
}

/// How much of a report the window shows: lines, and characters a line.
const REPORT_LINES: usize = 40;
const REPORT_LINE_CHARS: usize = 400;

/// `ESV.sheaf` → `ESV.report.txt`.
/// A done item's size, and a pack's once unpacked.
fn sizes(d: &crate::convert::Done) -> String {
    match d.unpacked {
        Some(u) => format!("{}; {} unpacked", size(d.bytes), size(u)),
        None => size(d.bytes),
    }
}

pub fn report_name(converted: &Path) -> String {
    let stem = converted.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "conversion".into());
    format!("{stem}.report.txt")
}

enum Action {
    Remove(usize),
    OpenFolder(PathBuf),
    ChooseReference(usize),
    SendToBarley(PathBuf),
    SaveCopy(PathBuf),
    SaveReport(usize),
}

impl ConvertApp {
    pub fn new() -> Self {
        ConvertApp {
            rows: vec![],
            out_dir: String::new(),
            replace: false,
            notices: vec![],
            messages: vec![],
            path_entry: String::new(),
            libraries: source::sword_libraries(),
            references: reference::installed(),
            pack_dir: reference::own_dir(),
            temps: vec![],
            worker: None,
            phone: false,
            insets: [0.0; 4],
            dark: None,
            last_check: f64::NEG_INFINITY,
            typing: false,
            typing_started: false,
            sent: vec![],
        }
    }

    /// The phone layout, without Android (for tests).
    pub fn phone() -> Self {
        ConvertApp { phone: true, replace: true, libraries: vec![], references: vec![], ..Self::new() }
    }

    /// The Android app: files are converted into its own folder, Bibles
    /// chosen before for the verse check are offered again.
    #[cfg(target_os = "android")]
    pub fn for_android() -> Self {
        let mut app = Self::phone();
        let out = crate::android::converted_dir();
        let _ = std::fs::create_dir_all(&out);
        app.out_dir = out.display().to_string();
        app.references = reference::in_dirs(&[crate::android::references_dir()]);
        app.pack_dir = Some(crate::android::references_dir());
        app
    }

    pub fn busy(&self) -> bool {
        self.worker.is_some()
    }

    /// Add what these files and folders hold.
    pub fn add(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() || self.busy() {
            return;
        }
        let f = source::find(&paths);
        if self.out_dir.trim().is_empty()
            && !f.items.is_empty()
            && let Some(parent) = std::path::absolute(&paths[0]).ok().and_then(|p| p.parent().map(Path::to_path_buf))
        {
            self.out_dir = parent.display().to_string();
        }
        self.notices.extend(f.errors);
        self.temps.extend(f.temps);
        for mut item in f.items {
            if item.kind == Kind::Bible {
                item.reference = reference::best_for(&self.references, &item.language).map(|r| r.path.clone());
            }
            let selected = item.refused.is_none();
            self.rows.push(Row { item, selected, status: Status::Ready });
        }
    }

    /// Check a Bible's verse numbering against this file (a Bible with the
    /// KJV's numbering).
    /// A signed pack (from the project library) is verified and installed
    /// first, into [`Self::pack_dir`].
    pub fn use_reference(&mut self, row: usize, path: &Path) {
        let opened = if reference::is_pack(path) {
            let r = match &self.pack_dir {
                Some(dir) => reference::from_pack(path, dir),
                None => Err("there's no folder to install packs into".into()),
            };
            // Android's picker copied the pack in among the references: only
            // the installed Bible is kept.
            if self.pack_dir.as_deref().is_some_and(|d| path.parent() == Some(d)) && r.as_ref().map_or(true, |r| r.path != path) {
                let _ = std::fs::remove_file(path);
            }
            r
        } else {
            reference::open(path)
        };
        match opened {
            Ok(r) => {
                if let Some(row) = self.rows.get_mut(row) {
                    row.item.reference = Some(r.path.clone());
                }
                self.references.retain(|o| o.path != r.path);
                self.references.push(r);
            }
            Err(e) => self.notices.push(e),
        }
    }

    /// A Bible just converted, with the KJV's numbering, can be compared
    /// with too: it is offered for the others, and chosen for those in its
    /// language that had none (so converting CrossWire's KJV first gives the
    /// rest something to be checked against, on a phone too).
    fn offer_reference(&mut self, path: &Path) {
        let Ok(r) = reference::open(path) else { return };
        if self.references.iter().any(|o| o.path == r.path) {
            return;
        }
        for row in &mut self.rows {
            if row.item.kind == Kind::Bible
                && row.item.reference.is_none()
                && matches!(row.status, Status::Ready | Status::Failed(_))
                && reference::best_for(std::slice::from_ref(&r), &row.item.language).is_some()
            {
                row.item.reference = Some(r.path.clone());
            }
        }
        self.references.push(r);
    }

    /// Ask for files or a folder to add: the desktop's dialog, or Android's
    /// picker (whose answer comes later, through [`Self::android_poll`]).
    fn ask_sources(&mut self, folder: bool) {
        #[cfg(not(target_os = "android"))]
        {
            let picked = if folder {
                rfd::FileDialog::new().pick_folders()
            } else {
                rfd::FileDialog::new()
                    .add_filter("Books, modules and commentaries", &["epub", "zip", "xml", "thml"])
                    .add_filter("All files", &["*"])
                    .pick_files()
            };
            if let Some(p) = picked {
                self.add(p);
            }
        }
        #[cfg(target_os = "android")]
        if let Err(e) = if folder { crate::android::pick_folder() } else { crate::android::pick_files() } {
            self.notices.push(format!("The system's file picker didn't open: {e}"));
        }
    }

    fn ask_reference(&mut self, i: usize) {
        #[cfg(not(target_os = "android"))]
        if let Some(p) = rfd::FileDialog::new().add_filter("Sheaf Bibles and packs", &["sheaf", "sheafpack"]).pick_file() {
            self.use_reference(i, &p);
        }
        #[cfg(target_os = "android")]
        if let Err(e) = crate::android::pick_reference(i) {
            self.notices.push(format!("The system's file picker didn't open: {e}"));
        }
    }

    /// Android: what the pickers brought back, the system bars' space and
    /// dark mode (checked a few times a second; the window is redrawn that
    /// often while open, so answers are seen).
    #[cfg(target_os = "android")]
    fn android_poll(&mut self, ctx: &egui::Context) {
        use crate::android::{self, Picked};
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        if now - self.last_check < 0.2 {
            return;
        }
        self.last_check = now;
        for p in android::take() {
            match p {
                Picked::Sources(paths) => self.add(paths),
                Picked::Reference(row, path) => self.use_reference(row, &path),
                Picked::Saved(name) => self.messages.push(format!("Saved a copy: {name}")),
                Picked::Error(e) => self.notices.push(e),
            }
        }
        self.insets = android::insets();
        let dark = android::dark_mode();
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
            android::set_bars_theme(dark);
        }
    }

    fn send(&mut self, path: PathBuf, to_barley: bool) {
        #[cfg(target_os = "android")]
        {
            let r = if to_barley { crate::android::send_to_barley(&path) } else { crate::android::save_copy(&path) };
            if let Err(e) = r {
                self.notices.push(e);
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = to_barley;
            self.sent.push(path);
        }
    }

    /// Save a finished item's whole report as a text file: the system's
    /// save dialog on a computer (beside the converted file at first),
    /// Android's on a phone.
    pub fn save_report(&mut self, i: usize) {
        let Some(Status::Done(d)) = self.rows.get(i).map(|r| &r.status) else { return };
        let (text, name) = (d.report_text(), report_name(&d.path));
        #[cfg(target_os = "android")]
        {
            let p = crate::android::converted_dir().join(&name);
            let r = std::fs::write(&p, text).map_err(|e| format!("The report couldn't be written: {e}")).and_then(|()| crate::android::save_copy(&p));
            if let Err(e) = r {
                self.notices.push(e);
            }
        }
        #[cfg(not(target_os = "android"))]
        {
            let mut dialog = rfd::FileDialog::new().set_file_name(&name).add_filter("Text", &["txt"]);
            if let Some(dir) = d.path.parent() {
                dialog = dialog.set_directory(dir);
            }
            if let Some(p) = dialog.save_file() {
                match std::fs::write(&p, text) {
                    Ok(()) => self.messages.push(format!("Saved the report: {}", p.display())),
                    Err(e) => self.notices.push(format!("The report couldn't be saved: {}: {e}", p.display())),
                }
            }
        }
    }

    /// Android's Back: close what is open, else leave.
    #[cfg(target_os = "android")]
    fn back(&mut self, ctx: &egui::Context) {
        if !ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::BrowserBack)) {
            return;
        }
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        } else if egui::Popup::is_any_open(ctx) {
            egui::Popup::close_all(ctx);
        } else {
            crate::android::leave();
        }
    }

    /// Start converting the selected items, one after another, on another thread.
    pub fn start(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let out_dir = PathBuf::from(self.out_dir.trim());
        let mut jobs = vec![];
        let mut names = std::collections::HashSet::new();
        for (i, row) in self.rows.iter_mut().enumerate() {
            if !row.selected || row.item.refused.is_some() {
                continue;
            }
            if self.out_dir.trim().is_empty() {
                row.status = Status::Failed("choose a folder to save in (below)".into());
                continue;
            }
            let job = convert::job(&row.item, &out_dir, self.replace).map(|mut job| {
                if row.item.kind == Kind::Bible {
                    job.strongs_reference = row.item.strongs.resolve(&self.references).map(|r| r.path.clone());
                }
                job
            });
            match job {
                Ok(job) if !names.insert(job.out.clone()) => row.status = Status::Failed(format!("another item is also saved as {}: change one file name", source::display_name(&job.out))),
                Ok(job) => {
                    row.status = Status::Waiting;
                    jobs.push((i, job));
                }
                Err(e) => row.status = Status::Failed(e),
            }
        }
        if jobs.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for (i, job) in jobs {
                let _ = tx.send((i, Status::Converting));
                ctx.request_repaint();
                let status = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| convert::run(&job))) {
                    Ok(Ok(done)) => Status::Done(done),
                    Ok(Err(e)) => Status::Failed(e),
                    Err(_) => {
                        let _ = std::fs::remove_file(convert::temp_path(&job.out));
                        Status::Failed("the converter stopped unexpectedly. This is a bug: please report it with the file that caused it.".into())
                    }
                };
                let _ = tx.send((i, status));
                ctx.request_repaint();
            }
        });
        self.worker = Some(rx);
    }

    fn poll(&mut self) {
        let Some(rx) = &self.worker else { return };
        let mut got = vec![];
        loop {
            match rx.try_recv() {
                Ok(m) => got.push(m),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    break;
                }
            }
        }
        for (i, st) in got {
            let bible = match &st {
                Status::Done(d) if self.rows.get(i).is_some_and(|r| r.item.kind == Kind::Bible) => Some(d.path.clone()),
                _ => None,
            };
            if let Some(r) = self.rows.get_mut(i) {
                if matches!(st, Status::Done(_)) {
                    r.selected = false;
                }
                r.status = st;
            }
            if let Some(p) = bible {
                self.offer_reference(&p);
            }
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll();
        let busy = self.busy();
        let dropped: Vec<PathBuf> = ui.ctx().input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            self.add(dropped);
        }

        egui::Panel::top("top").show(ui, |ui| {
            ui.add_space(8.0);
            ui.heading("Sheaf Converter");
            if !self.phone || self.rows.is_empty() {
                ui.label("Make Sheaf files from books, Bibles, commentaries and dictionaries you have, to read in Barley or any other Sheaf reader. Files locked with DRM (copy protection) are refused.");
                ui.label(RichText::new("Look in Barley's library first (Library › Online repositories): what's there was converted with more care, checked against other editions and signed, so it's better than a copy made here.").strong());
            }
            ui.add_space(4.0);
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Add files…").clicked() {
                        self.ask_sources(false);
                    }
                    if ui.button("Add a folder…").clicked() {
                        self.ask_sources(true);
                    }
                    for lib in self.libraries.clone() {
                        if ui.button("Add my SWORD library").on_hover_text(lib.display().to_string()).clicked() {
                            self.add(vec![lib]);
                        }
                    }
                });
                if self.phone {
                    return;
                }
                ui.horizontal(|ui| {
                    let label = ui.label("or a path:");
                    let w = (ui.available_width() - 70.0).max(120.0);
                    let r = ui.add(egui::TextEdit::singleline(&mut self.path_entry).hint_text("a file or folder").desired_width(w)).labelled_by(label.id);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (ui.button("Add").clicked() || enter) && !self.path_entry.trim().is_empty() {
                        let p = PathBuf::from(self.path_entry.trim().trim_matches('"'));
                        self.path_entry.clear();
                        self.add(vec![p]);
                    }
                });
            });
            let mut dismiss = None;
            for (i, n) in self.notices.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = Some(i);
                    }
                    ui.colored_label(red(ui), n);
                });
            }
            if let Some(i) = dismiss {
                self.notices.remove(i);
            }
            let mut dismiss = None;
            for (i, n) in self.messages.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = Some(i);
                    }
                    ui.colored_label(green(ui), n);
                });
            }
            if let Some(i) = dismiss {
                self.messages.remove(i);
            }
            ui.add_space(6.0);
        });

        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(6.0);
            ui.add_enabled_ui(!busy && !self.phone, |ui| {
                if self.phone {
                    return;
                }
                ui.horizontal(|ui| {
                    let label = ui.label("Save in");
                    let w = (ui.available_width() - 100.0).max(120.0);
                    ui.add(egui::TextEdit::singleline(&mut self.out_dir).hint_text("a folder").desired_width(w)).labelled_by(label.id);
                    #[cfg(not(target_os = "android"))]
                    if ui.button("Choose…").clicked() {
                        let mut d = rfd::FileDialog::new();
                        if Path::new(self.out_dir.trim()).is_dir() {
                            d = d.set_directory(self.out_dir.trim());
                        }
                        if let Some(dir) = d.pick_folder() {
                            self.out_dir = dir.display().to_string();
                        }
                    }
                });
                ui.checkbox(&mut self.replace, "Replace files that are already there");
            });
            ui.horizontal(|ui| {
                let n = self.rows.iter().filter(|r| r.selected && r.item.refused.is_none()).count();
                let text = match n {
                    0 => "Convert".to_string(),
                    1 => "Convert 1 item".to_string(),
                    n => format!("Convert {n} items"),
                };
                if ui.add_enabled(!busy && n > 0, egui::Button::new(RichText::new(text).strong())).clicked() {
                    self.start(ui.ctx());
                }
                if busy {
                    ui.spinner();
                    ui.label("Converting…");
                }
                let finished = self.rows.iter().any(|r| matches!(r.status, Status::Done(_)));
                if ui.add_enabled(!busy && finished, egui::Button::new("Remove finished")).clicked() {
                    let gone: Vec<usize> = (0..self.rows.len()).filter(|&i| matches!(self.rows[i].status, Status::Done(_))).rev().collect();
                    for i in gone {
                        self.remove(i);
                    }
                }
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            if self.rows.is_empty() {
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| welcome(ui, self.phone));
                return;
            }
            let mut actions = vec![];
            let refs = &self.references;
            let phone = self.phone;
            let keyboard = self.insets[2];
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (i, row) in self.rows.iter_mut().enumerate() {
                    row_ui(ui, i, row, refs, busy, phone, &mut actions);
                    ui.add_space(6.0);
                }
                // a phone's keyboard covers the lower half: keep the field
                // being typed in above it
                if phone
                    && let Some(id) = ui.memory(|m| m.focused())
                    && let Some(r) = ui.ctx().read_response(id)
                    && keyboard > 0.0
                    && !ui.clip_rect().contains_rect(r.rect)
                {
                    ui.scroll_to_rect(r.rect, Some(egui::Align::Center));
                }
            });
            for a in actions {
                match a {
                    Action::Remove(i) => self.remove(i),
                    Action::SendToBarley(p) => self.send(p, true),
                    Action::SaveCopy(p) => self.send(p, false),
                    Action::SaveReport(i) => self.save_report(i),
                    Action::OpenFolder(p) => {
                        if let Err(e) = open_folder(&p) {
                            self.notices.push(e);
                        }
                    }
                    Action::ChooseReference(i) => self.ask_reference(i),
                }
            }
        });

        drop_overlay(ui.ctx());
    }
}

/// Frames drawn so far: once a few have been, the way to the GPU works
/// (see `main.rs`).
pub static FRAMES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl eframe::App for ConvertApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        #[cfg(target_os = "android")]
        {
            self.android_poll(ui.ctx());
            self.back(ui.ctx());
        }
        self.show_inset(ui);
        #[cfg(target_os = "android")]
        {
            // the keyboard for a focused text field: shown again when the
            // field is tapped, in case it was put away
            let typing = ui.ctx().output(|o| o.ime.is_some());
            if typing != self.typing || (typing && ui.ctx().input(|i| i.pointer.any_pressed())) {
                self.typing = typing;
                crate::android::set_typing(typing);
            }
        }
        FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    /// Android: what the keyboard typed, through `TextInput.java`.
    #[cfg(target_os = "android")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !self.typing_started {
            self.typing_started = true;
            if let Err(e) = crate::android::start_typing(ctx) {
                crate::android::log(&format!("typing: {e}"));
            }
        }
        raw.events.extend(crate::android::typed());
    }
}

impl ConvertApp {
    /// The window inside the space the system bars and the keyboard leave
    /// (Android draws apps under them).
    pub fn show_inset(&mut self, ui: &mut egui::Ui) {
        let [t, r, b, l] = self.insets;
        if t + r + b + l == 0.0 {
            return self.show(ui);
        }
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0.0, ui.visuals().panel_fill);
        let rect = egui::Rect::from_min_max(full.min + egui::vec2(l, t), full.max - egui::vec2(r, b));
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect);
            self.show(ui)
        });
    }

    /// Remove a row. On a phone its converted file goes too: it lives in
    /// the app's own folder, and was sent to Barley or saved elsewhere.
    fn remove(&mut self, i: usize) {
        if i >= self.rows.len() {
            return;
        }
        let row = self.rows.remove(i);
        if self.phone
            && let Status::Done(d) = row.status
        {
            let _ = std::fs::remove_file(&d.path);
            if let Some(dir) = d.path.parent() {
                let _ = std::fs::remove_file(dir.join(report_name(&d.path)));
            }
            self.references.retain(|r| r.path != d.path);
            for r in &mut self.rows {
                if r.item.strongs == StrongsRef::Chosen(d.path.clone()) {
                    r.item.strongs = StrongsRef::Default;
                }
            }
            for r in &mut self.rows {
                if r.item.reference.as_ref() == Some(&d.path) {
                    r.item.reference = None;
                }
            }
        }
    }
}

fn welcome(ui: &mut egui::Ui, phone: bool) {
    ui.add_space(16.0);
    ui.label(RichText::new(if phone { "Add files or a folder with the buttons above, or share them to the converter from another app." } else { "Drop files or folders here, or add them with the buttons above." }).size(17.0));
    ui.add_space(10.0);
    ui.label("It converts:");
    for (what, how) in [
        ("EPUB books", ".epub files without DRM"),
        ("SWORD modules", "Bibles, commentaries and dictionaries from CrossWire and other SWORD libraries: the module's .zip, or a folder holding mods.d"),
        ("USFM Bibles", "a folder or .zip of .usfm or .sfm files, such as eBible.org's"),
        ("ThML commentaries", "CCEL's .xml files; pick all of a commentary's volumes together"),
    ] {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("•  {what}:")).strong());
            ui.label(how);
        });
    }
    ui.add_space(10.0);
    ui.label("You'll say what licence each one has: public domain, your own copy for your own reading, or another licence. Nothing is converted without one.");
    if phone {
        ui.label("Books: you can fix the author and translator, and leave out parts such as a publisher's notes or an index. Bibles: the verse numbering can be checked against a Bible with the KJV's numbering, to find verses that would show beside the wrong verse. Download the KJV's pack from the project library (barley-bible.github.io/library) and choose it, or convert CrossWire's KJV module first: the Bibles after it are checked against it.");
        ui.label("When a file is done, send it to Barley, or save a copy. The converter keeps its own copies only while it is open.");
    } else {
        ui.label("Books: you can fix the author and translator, and leave out parts such as a publisher's notes or an index. Bibles: the verse numbering is checked against a Bible you have in Barley, such as the KJV, or a Bible's pack downloaded from the project library (barley-bible.github.io/library), to find verses that would show beside the wrong verse.");
        ui.label("In Barley, open the new file with Library › Add my own file…");
    }
}

fn row_ui(ui: &mut egui::Ui, i: usize, row: &mut Row, refs: &[Reference], busy: bool, phone: bool, actions: &mut Vec<Action>) {
    let red = red(ui);
    let green = green(ui);
    let orange = orange(ui);
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let item = &mut row.item;
        let title = RichText::new(&item.title).strong().size(16.5);
        let kind = RichText::new(format!("{}, {}", item.kind.name(), item.input.format())).weak();
        let status = |ui: &mut egui::Ui, status: &Status| match status {
            Status::Ready => {}
            Status::Waiting => {
                ui.label("waiting");
            }
            Status::Converting => {
                ui.spinner();
                ui.label("converting");
            }
            Status::Done(d) if d.warning.is_some() => {
                ui.colored_label(orange, "done: see the warning");
            }
            Status::Done(_) => {
                ui.colored_label(green, "done");
            }
            Status::Failed(_) => {
                ui.colored_label(red, "not converted");
            }
        };
        if phone {
            // a phone is narrow: the title on its own lines, then the rest
            if item.refused.is_none() {
                ui.add_enabled(!busy, egui::Checkbox::new(&mut row.selected, title));
            } else {
                ui.label(title);
            }
            ui.horizontal(|ui| {
                ui.label(kind);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!busy, egui::Button::new("Remove").small()).clicked() {
                        actions.push(Action::Remove(i));
                    }
                });
            });
            if !matches!(row.status, Status::Ready) {
                ui.horizontal(|ui| status(ui, &row.status));
            }
        } else {
            ui.horizontal(|ui| {
                if item.refused.is_none() {
                    ui.add_enabled(!busy, egui::Checkbox::new(&mut row.selected, title));
                } else {
                    ui.label(title);
                }
                ui.label(kind);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add_enabled(!busy, egui::Button::new("Remove").small()).clicked() {
                        actions.push(Action::Remove(i));
                    }
                    status(ui, &row.status);
                });
            });
        }
        if phone {
            // where the converter's copy is means nothing to the user: its name
            ui.label(RichText::new(source::display_name(Path::new(&item.origin))).weak().small());
        } else {
            ui.label(RichText::new(&item.origin).weak().small());
        }
        for line in &item.info {
            ui.label(RichText::new(line).small());
        }
        match &row.status {
            Status::Done(d) => {
                if phone {
                    ui.colored_label(green, format!("Converted: {} ({})", source::display_name(&d.path), sizes(d)));
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(RichText::new("Send to Barley").strong()).clicked() {
                            actions.push(Action::SendToBarley(d.path.clone()));
                        }
                        if ui.button("Save a copy…").clicked() {
                            actions.push(Action::SaveCopy(d.path.clone()));
                        }
                    });
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(green, format!("Saved {} ({})", d.path.display(), sizes(d)));
                        if let Some(dir) = d.path.parent()
                            && ui.small_button("Show folder").clicked()
                        {
                            actions.push(Action::OpenFolder(dir.to_path_buf()));
                        }
                    });
                }
                if let Some(w) = &d.warning {
                    ui.colored_label(orange, w);
                }
                egui::CollapsingHeader::new("What was converted").id_salt(("report", i)).show(ui, |ui| {
                    // long lists are cut short here; the saved report has them whole
                    let mut cut = false;
                    for line in d.report.iter().take(REPORT_LINES) {
                        if line.chars().count() > REPORT_LINE_CHARS {
                            ui.label(format!("{}…", line.chars().take(REPORT_LINE_CHARS).collect::<String>()));
                            cut = true;
                        } else {
                            ui.label(line);
                        }
                    }
                    if d.report.len() > REPORT_LINES {
                        ui.label(RichText::new(format!("… and {} more lines", d.report.len() - REPORT_LINES)).weak());
                        cut = true;
                    }
                    if cut {
                        ui.label(RichText::new("Some lists are shortened here. The saved report has everything.").weak());
                    }
                });
                if ui.button("Save the report…").on_hover_text("Everything about this conversion as a text file, with every list in full").clicked() {
                    actions.push(Action::SaveReport(i));
                }
            }
            Status::Failed(e) => {
                ui.colored_label(red, e);
            }
            _ => {}
        }
        if let Some(r) = &item.refused {
            ui.colored_label(red, format!("Can't be converted: {r}"));
            return;
        }
        let unset = item.licence.resolve().is_err();
        ui.horizontal_wrapped(|ui| {
            ui.label("Licence:");
            if unset {
                ui.colored_label(red, RichText::new(item.licence.summary()).strong());
            } else {
                ui.label(RichText::new(item.licence.summary()).strong());
            }
            ui.label(RichText::new(format!("Saved as {}", item.file_name)).weak());
        });
        if item.kind == Kind::Bible {
            ui.label(match &item.reference {
                Some(p) => format!("Verse numbering: checked against the {} after converting", refs.iter().find(|r| &r.path == p).map(|r| r.abbrev.as_str()).unwrap_or("chosen Bible")),
                None => "Verse numbering: not checked (no Bible to compare with chosen)".to_string(),
            });
        }
        if let (Input::Epub { book, .. }, Some(e)) = (&item.input, &item.book) {
            let kept = e.keep.iter().filter(|k| **k).count();
            if kept < book.sections.len() {
                ui.label(format!("Sections kept: {kept} of {}", book.sections.len()));
            }
        }
        ui.add_enabled_ui(!busy, |ui| {
            let title = match item.kind {
                Kind::Book => "Licence, names and contents",
                Kind::Bible => "Licence, names and verse check",
                _ => "Licence and names",
            };
            egui::CollapsingHeader::new(title).id_salt(("details", i)).default_open(unset).show(ui, |ui| details_ui(ui, i, item, refs, phone, actions));
        });
    });
}

fn details_ui(ui: &mut egui::Ui, i: usize, item: &mut Item, refs: &[Reference], phone: bool, actions: &mut Vec<Action>) {
    licence_ui(ui, i, &mut item.licence, item.stated_text.as_deref(), matches!(item.input, Input::Epub { .. }));
    ui.add_space(8.0);
    ui.label(RichText::new("Names").strong());
    // beside their labels in a wide window, under them on a phone
    let narrow = phone || ui.available_width() < 560.0;
    let body = |ui: &mut egui::Ui| {
        let field = |ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, width: f32, lines: usize| {
            let l = ui.label(label);
            let w = if narrow { ui.available_width() } else { width };
            let edit = if lines > 1 { egui::TextEdit::multiline(value).desired_rows(lines) } else { egui::TextEdit::singleline(value) };
            ui.add(edit.hint_text(hint).desired_width(w)).labelled_by(l.id);
            if narrow {
                ui.add_space(2.0);
            } else {
                ui.end_row();
            }
        };
        // a SWORD module's title, short name and id can be changed too; its
        // language is the module's
        field(ui, "Title", &mut item.title, "", 420.0, 1);
        field(ui, "Short name", &mut item.abbrev, "for tabs, e.g. WEB", 140.0, 1);
        if item.names_editable {
            field(ui, "Language", &mut item.language, "a code such as en, de or he", 140.0, 1);
            if let Some(b) = &mut item.book {
                field(ui, "Authors", &mut b.authors, "one per line", 420.0, 2);
                field(ui, "Translators", &mut b.translators, "one per line", 420.0, 2);
                field(ui, "Year of the edition", &mut b.published, "e.g. 1895", 140.0, 1);
            }
            if matches!(item.input, Input::Usfm { .. } | Input::Thml { .. }) {
                field(ui, "Where it came from", &mut item.source, "a web address, or the publisher", 420.0, 1);
            }
        }
        field(ui, "File name", &mut item.file_name, "", 300.0, 1);
        ui.label("Save as");
        let was = item.pack;
        ui.vertical(|ui| {
            ui.radio_value(&mut item.pack, true, "A pack (.sheafpack): far smaller, for keeping and sharing; Barley 1.5 or later adds it");
            ui.radio_value(&mut item.pack, false, "A Sheaf file (.sheaf): larger, but any program that reads SQLite can open it");
        });
        if item.pack != was {
            item.file_name = source::with_extension(&item.file_name, item.pack);
        }
        if narrow {
            ui.add_space(2.0);
        } else {
            ui.end_row();
        }
        // Barley keeps one resource for each id: two editions of one SWORD
        // module (the NASB 1995 and 2020) need ids of their own to be kept side by side
        let hint = if item.names_editable { "e.g. local.usfm.web" } else { "e.g. org.crosswire.nasb-1995" };
        field(ui, "Resource id", &mut item.id, hint, 300.0, 1);
        if !item.names_editable {
            if !narrow {
                ui.label("");
            }
            ui.label(RichText::new("Another file with the same id replaces this one in Barley: give each edition its own.").weak());
            if !narrow {
                ui.end_row();
            }
        }
    };
    if narrow {
        ui.vertical(body);
    } else {
        egui::Grid::new(("names", i)).num_columns(2).spacing([12.0, 6.0]).show(ui, body);
    }
    #[cfg(feature = "sword")]
    if let Input::Sword { split_verses, .. } = &mut item.input
        && item.kind == crate::source::Kind::Commentary
    {
        ui.checkbox(split_verses, "Split chapter-long entries at bold \"Verse N.\" markers (for the Treasury of David)");
    }
    if let (Input::Epub { book, .. }, Some(edit)) = (&item.input, item.book.as_mut()) {
        contents_ui(ui, i, &book.sections, edit, phone);
    }
    if item.kind == Kind::Bible {
        verse_check_ui(ui, i, item, refs, phone, actions);
    }
}

/// A book's sections, each with a tick: unticked ones are left out.
fn contents_ui(ui: &mut egui::Ui, i: usize, sections: &[sheaf_import_epub::Section], edit: &mut source::BookEdit, phone: bool) {
    let n = sections.len();
    let kept = edit.keep.iter().filter(|k| **k).count();
    egui::CollapsingHeader::new(format!("Contents: {kept} of {n} sections kept")).id_salt(("contents", i)).show(ui, |ui| {
        let how = if phone { "Touch and hold" } else { "Right-click" };
        ui.label(RichText::new(format!("Untick what you don't want, such as a publisher's notes or an index. {how} a section to leave out everything before or after it.")).small());
        ui.horizontal(|ui| {
            if ui.small_button("Keep all").clicked() {
                edit.keep.fill(true);
            }
            if ui.small_button("Leave all out").clicked() {
                edit.keep.fill(false);
            }
        });
        egui::ScrollArea::vertical().max_height(320.0).id_salt(("contents-scroll", i)).show(ui, |ui| {
            for (j, s) in sections.iter().enumerate() {
                let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                ui.horizontal(|ui| {
                    ui.add_space(18.0 * s.depth as f32);
                    let mut on = edit.keep[j];
                    let title = if s.title.trim().is_empty() { "(a section without a title)" } else { s.title.as_str() };
                    let r = ui.checkbox(&mut on, title);
                    if r.changed() {
                        edit.set(sections, j, on);
                    }
                    r.context_menu(|ui| {
                        if ui.button("Leave out everything before this").clicked() {
                            edit.keep[..j].fill(false);
                            ui.close();
                        }
                        if ui.button("Leave out everything after this").clicked() {
                            // this section's own parts stay
                            let end = (j + 1..n).find(|&k| sections[k].depth <= s.depth).unwrap_or(n);
                            edit.keep[end..].fill(false);
                            ui.close();
                        }
                        if ui.button("Keep everything").clicked() {
                            edit.keep.fill(true);
                            ui.close();
                        }
                    });
                    ui.label(RichText::new(format!("{words} words")).weak().small());
                });
            }
        });
    });
}

/// Which Bible a new Bible's verse numbering is compared with.
fn verse_check_ui(ui: &mut egui::Ui, i: usize, item: &mut Item, refs: &[Reference], phone: bool, actions: &mut Vec<Action>) {
    ui.add_space(8.0);
    ui.label(RichText::new("Verse numbering").strong());
    ui.label("After converting, each verse is compared with a Bible in the same language that uses the KJV's numbering, to find verses that would show beside the wrong verse of other Bibles.");
    let current = match &item.reference {
        Some(p) => refs.iter().find(|r| &r.path == p).map(|r| r.label()).unwrap_or_else(|| p.display().to_string()),
        None => "Don't check".to_string(),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label("Compare with");
        ui.menu_button(current, |ui| {
            for r in refs {
                if ui.selectable_label(item.reference.as_ref() == Some(&r.path), format!("{} ({})", r.label(), r.language)).clicked() {
                    item.reference = Some(r.path.clone());
                    ui.close();
                }
            }
            if ui.selectable_label(item.reference.is_none(), "Don't check").clicked() {
                item.reference = None;
                ui.close();
            }
        });
        if ui.button("Choose a Bible file…").clicked() {
            actions.push(Action::ChooseReference(i));
        }
    });
    if refs.is_empty() && phone {
        ui.label(RichText::new("No Bible to compare with yet. Choose the KJV's .sheafpack from the project library (barley-bible.github.io/library) or a .sheaf Bible that uses the KJV's numbering, or convert one here first, such as CrossWire's KJV module: Bibles converted here are offered for the ones after them.").weak());
    } else if refs.is_empty() {
        ui.label(RichText::new("No Bible to compare with was found in Barley's library. Install the KJV in Barley, or choose its .sheafpack from the project library (barley-bible.github.io/library) or a .sheaf Bible that uses the KJV's numbering.").weak());
    } else if let Some(r) = item.reference.as_ref().and_then(|p| refs.iter().find(|r| &r.path == p))
        && reference::best_for(std::slice::from_ref(r), &item.language).is_none()
    {
        ui.colored_label(orange(ui), format!("The {} is in another language ({}): the check compares words, so choose a Bible in this one ({}).", r.abbrev, r.language, item.language));
    }
    ui.add_space(8.0);
    ui.label(RichText::new("Strong's numbers").strong());
    let tagged: Vec<&Reference> = refs.iter().filter(|r| r.strongs).collect();
    if tagged.is_empty() {
        ui.label(
            RichText::new("If it has any, they can't be checked: that needs the BSB or the KJV from the project library, installed in Barley or chosen here as its .sheafpack (the BSB is best for it).").weak(),
        );
        return;
    }
    ui.label("If it has any, each verse's numbers are looked for in the same verse of a Bible from the project library that has them. Any language will do: the numbers name the original words. The BSB tags nearly every word, so it suits most Bibles; a Bible made from the KJV is closest to the KJV.");
    let default = reference::for_strongs(refs).map(|r| r.abbrev.clone()).unwrap_or_default();
    let current = match &item.strongs {
        StrongsRef::Default => format!("{default} (the default)"),
        StrongsRef::Off => "Don't check".to_string(),
        StrongsRef::Chosen(p) => tagged.iter().find(|r| &r.path == p).map(|r| r.label()).unwrap_or_else(|| format!("{default} (the default)")),
    };
    ui.horizontal_wrapped(|ui| {
        ui.label("Compare with");
        ui.menu_button(current, |ui| {
            if ui.selectable_label(item.strongs == StrongsRef::Default, format!("{default} (the default)")).clicked() {
                item.strongs = StrongsRef::Default;
                ui.close();
            }
            for r in &tagged {
                let chosen = item.strongs == StrongsRef::Chosen(r.path.clone());
                if ui.selectable_label(chosen, format!("{} ({})", r.label(), r.language)).clicked() {
                    item.strongs = StrongsRef::Chosen(r.path.clone());
                    ui.close();
                }
            }
            if ui.selectable_label(item.strongs == StrongsRef::Off, "Don't check").clicked() {
                item.strongs = StrongsRef::Off;
                ui.close();
            }
        });
    });
}

fn licence_ui(ui: &mut egui::Ui, i: usize, l: &mut LicenceEdit, stated_text: Option<&str>, book: bool) {
    ui.label(RichText::new("Licence").strong());
    if let Some(t) = stated_text {
        ui.label(format!("{} says: {t}", if book { "The book" } else { "The module" }));
    }
    if let Some(s) = l.stated.clone() {
        ui.radio_value(&mut l.choice, Choice::Stated, format!("As the module states: {s}"));
    }
    ui.radio_value(&mut l.choice, Choice::PublicDomain, "Public domain: free of copyright, anyone may use and share it");
    ui.radio_value(&mut l.choice, Choice::Personal, "My own copy, for my own reading: not to be shared");
    ui.radio_value(&mut l.choice, Choice::Other, "Another licence");
    if l.choice == Choice::Other {
        ui.indent(("other", i), |ui| {
            ui.horizontal(|ui| {
                let label = ui.label("SPDX id");
                let r = ui.add(egui::TextEdit::singleline(&mut l.spdx).hint_text("e.g. CC-BY-SA-4.0").desired_width(220.0)).labelled_by(label.id);
                if r.changed() {
                    l.uses = Uses::for_spdx(&l.spdx);
                }
                ui.menu_button("Common licences", |ui| {
                    for c in COMMON {
                        if ui.selectable_label(l.spdx == *c, *c).clicked() {
                            l.spdx = c.to_string();
                            l.uses = Uses::for_spdx(c);
                            ui.close();
                        }
                    }
                });
            });
            if !l.spdx.trim().is_empty()
                && let Err(e) = check_spdx(l.spdx.trim())
            {
                ui.colored_label(red(ui), e);
            }
            ui.label("It allows:");
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut l.uses.redistribute, "sharing copies");
                ui.checkbox(&mut l.uses.modify, "changes");
                ui.checkbox(&mut l.uses.commercial, "commercial use");
                ui.checkbox(&mut l.uses.ai, "study assistants (AI) reading it");
            });
        });
    }
    ui.horizontal(|ui| {
        let label = ui.label("Notes");
        let w = ui.available_width().min(520.0);
        ui.add(egui::TextEdit::singleline(&mut l.notes).hint_text("why this licence applies (kept with the file)").desired_width(w)).labelled_by(label.id);
    });
}

fn size(bytes: u64) -> String {
    if bytes >= 1_000_000 { format!("{:.1} MB", bytes as f64 / 1e6) } else { format!("{} KB", bytes.div_ceil(1000)) }
}

fn drop_overlay(ctx: &egui::Context) {
    if ctx.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
    let rect = ctx.content_rect();
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(160));
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Drop to add", egui::FontId::proportional(28.0), Color32::WHITE);
}

fn open_folder(p: &Path) -> Result<(), String> {
    let cmd = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(cmd).arg(p).spawn().map(drop).map_err(|e| format!("couldn't open {}: {e}", p.display()))
}
