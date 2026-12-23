//! The window: add files and folders, check each item's names and licence,
//! convert.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};

use eframe::egui::{self, Color32, RichText};

use crate::convert::{self, Done};
use crate::licence::{COMMON, Choice, LicenceEdit, Uses, check_spdx};
use crate::source::{self, Input, Item, TempDir};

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
    /// The "or type a path" box.
    pub path_entry: String,
    libraries: Vec<PathBuf>,
    temps: Vec<TempDir>,
    worker: Option<mpsc::Receiver<(usize, Status)>>,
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

fn green(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0x7e, 0xd6, 0x95) } else { GREEN }
}

enum Action {
    Remove(usize),
    OpenFolder(PathBuf),
}

impl ConvertApp {
    pub fn new() -> Self {
        ConvertApp {
            rows: vec![],
            out_dir: String::new(),
            replace: false,
            notices: vec![],
            path_entry: String::new(),
            libraries: source::sword_libraries(),
            temps: vec![],
            worker: None,
        }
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
        for item in f.items {
            let selected = item.refused.is_none();
            self.rows.push(Row { item, selected, status: Status::Ready });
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
            match convert::job(&row.item, &out_dir, self.replace) {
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
        loop {
            match rx.try_recv() {
                Ok((i, st)) => {
                    if let Some(r) = self.rows.get_mut(i) {
                        if matches!(st, Status::Done(_)) {
                            r.selected = false;
                        }
                        r.status = st;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.worker = None;
                    break;
                }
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
            ui.label("Make Sheaf files from books, Bibles, commentaries and dictionaries you have, to read in Barley or any other Sheaf reader. Files locked with DRM (copy protection) are refused.");
            ui.add_space(4.0);
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Add files…").clicked()
                        && let Some(files) = rfd::FileDialog::new()
                            .add_filter("Books, modules and commentaries", &["epub", "zip", "xml", "thml"])
                            .add_filter("All files", &["*"])
                            .pick_files()
                    {
                        self.add(files);
                    }
                    if ui.button("Add a folder…").clicked()
                        && let Some(dirs) = rfd::FileDialog::new().pick_folders()
                    {
                        self.add(dirs);
                    }
                    for lib in self.libraries.clone() {
                        if ui.button("Add my SWORD library").on_hover_text(lib.display().to_string()).clicked() {
                            self.add(vec![lib]);
                        }
                    }
                });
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
                ui.horizontal(|ui| {
                    if ui.small_button("Dismiss").clicked() {
                        dismiss = Some(i);
                    }
                    ui.colored_label(red(ui), n);
                });
            }
            if let Some(i) = dismiss {
                self.notices.remove(i);
            }
            ui.add_space(6.0);
        });

        egui::Panel::bottom("bottom").show(ui, |ui| {
            ui.add_space(6.0);
            ui.add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    let label = ui.label("Save in");
                    let w = (ui.available_width() - 100.0).max(120.0);
                    ui.add(egui::TextEdit::singleline(&mut self.out_dir).hint_text("a folder").desired_width(w)).labelled_by(label.id);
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
                    self.rows.retain(|r| !matches!(r.status, Status::Done(_)));
                }
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            if self.rows.is_empty() {
                welcome(ui);
                return;
            }
            let mut actions = vec![];
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for (i, row) in self.rows.iter_mut().enumerate() {
                    row_ui(ui, i, row, busy, &mut actions);
                    ui.add_space(6.0);
                }
            });
            for a in actions {
                match a {
                    Action::Remove(i) => {
                        self.rows.remove(i);
                    }
                    Action::OpenFolder(p) => {
                        if let Err(e) = open_folder(&p) {
                            self.notices.push(e);
                        }
                    }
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
        self.show(ui);
        FRAMES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

fn welcome(ui: &mut egui::Ui) {
    ui.add_space(16.0);
    ui.label(RichText::new("Drop files or folders here, or add them with the buttons above.").size(17.0));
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
    ui.label("In Barley, open the new file with Library › Add my own file…");
}

fn row_ui(ui: &mut egui::Ui, i: usize, row: &mut Row, busy: bool, actions: &mut Vec<Action>) {
    let red = red(ui);
    let green = green(ui);
    egui::Frame::group(ui.style()).inner_margin(10.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let item = &mut row.item;
        ui.horizontal(|ui| {
            let title = RichText::new(&item.title).strong().size(16.5);
            if item.refused.is_none() {
                ui.add_enabled(!busy, egui::Checkbox::new(&mut row.selected, title));
            } else {
                ui.label(title);
            }
            ui.label(RichText::new(format!("{}, {}", item.kind.name(), item.input.format())).weak());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(!busy, egui::Button::new("Remove").small()).clicked() {
                    actions.push(Action::Remove(i));
                }
                match &row.status {
                    Status::Ready => {}
                    Status::Waiting => {
                        ui.label("waiting");
                    }
                    Status::Converting => {
                        ui.spinner();
                        ui.label("converting");
                    }
                    Status::Done(_) => {
                        ui.colored_label(green, "done");
                    }
                    Status::Failed(_) => {
                        ui.colored_label(red, "not converted");
                    }
                }
            });
        });
        ui.label(RichText::new(&item.origin).weak().small());
        for line in &item.info {
            ui.label(RichText::new(line).small());
        }
        match &row.status {
            Status::Done(d) => {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(green, format!("Saved {} ({})", d.path.display(), size(d.bytes)));
                    if let Some(dir) = d.path.parent()
                        && ui.small_button("Show folder").clicked()
                    {
                        actions.push(Action::OpenFolder(dir.to_path_buf()));
                    }
                });
                egui::CollapsingHeader::new("What was converted").id_salt(("report", i)).show(ui, |ui| {
                    for line in &d.report {
                        ui.label(line);
                    }
                });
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
        ui.add_enabled_ui(!busy, |ui| {
            egui::CollapsingHeader::new("Names and licence").id_salt(("details", i)).default_open(unset).show(ui, |ui| details_ui(ui, i, item));
        });
    });
}

fn details_ui(ui: &mut egui::Ui, i: usize, item: &mut Item) {
    licence_ui(ui, i, &mut item.licence, item.stated_text.as_deref(), matches!(item.input, Input::Epub { .. }));
    ui.add_space(8.0);
    ui.label(RichText::new("Names").strong());
    egui::Grid::new(("names", i)).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        let field = |ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str, width: f32| {
            let l = ui.label(label);
            ui.add(egui::TextEdit::singleline(value).hint_text(hint).desired_width(width)).labelled_by(l.id);
            ui.end_row();
        };
        if item.names_editable {
            field(ui, "Title", &mut item.title, "", 420.0);
            field(ui, "Short name", &mut item.abbrev, "for tabs, e.g. WEB", 140.0);
            field(ui, "Language", &mut item.language, "a code such as en, de or he", 140.0);
            if matches!(item.input, Input::Usfm { .. } | Input::Thml { .. }) {
                field(ui, "Where it came from", &mut item.source, "a web address, or the publisher", 420.0);
            }
        } else {
            ui.label("Short name");
            ui.label(&item.abbrev);
            ui.end_row();
        }
        field(ui, "File name", &mut item.file_name, "", 300.0);
        if item.names_editable {
            field(ui, "Resource id", &mut item.id, "e.g. local.usfm.web", 300.0);
        }
    });
    #[cfg(feature = "sword")]
    if let Input::Sword { split_verses, .. } = &mut item.input
        && item.kind == crate::source::Kind::Commentary
    {
        ui.checkbox(split_verses, "Split chapter-long entries at bold \"Verse N.\" markers (for the Treasury of David)");
    }
    if let Input::Epub { book, .. } = &item.input {
        egui::CollapsingHeader::new(format!("Contents ({} sections)", book.sections.len())).id_salt(("contents", i)).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(220.0).id_salt(("contents-scroll", i)).show(ui, |ui| {
                for s in &book.sections {
                    let words: usize = s.runs.iter().map(|r| r.text.split_whitespace().count()).sum();
                    ui.horizontal(|ui| {
                        ui.add_space(16.0 * s.depth as f32);
                        ui.label(&s.title);
                        ui.label(RichText::new(format!("{words} words")).weak().small());
                    });
                }
            });
        });
    }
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
