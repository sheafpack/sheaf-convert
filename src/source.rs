//! What a file or folder is, and the items it holds (each becomes one
//! `.sheaf` file).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::licence::LicenceEdit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Book,
    Bible,
    Commentary,
    Dictionary,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Book => "Book",
            Kind::Bible => "Bible",
            Kind::Commentary => "Commentary",
            Kind::Dictionary => "Dictionary",
        }
    }
}

/// What an importer needs to read an item.
#[derive(Clone)]
pub enum Input {
    Epub { path: PathBuf, book: Arc<sheaf_import_epub::Book> },
    #[cfg(feature = "sword")]
    Sword { module: sheaf_import_sword::Module, split_verses: bool },
    Usfm { files: Vec<PathBuf> },
    /// The volumes, in order.
    Thml { files: Vec<PathBuf> },
}

impl Input {
    pub fn format(&self) -> &'static str {
        match self {
            Input::Epub { .. } => "EPUB",
            #[cfg(feature = "sword")]
            Input::Sword { .. } => "SWORD module",
            Input::Usfm { .. } => "USFM",
            Input::Thml { .. } => "ThML",
        }
    }
}

/// One thing to convert.
#[derive(Clone)]
pub struct Item {
    pub kind: Kind,
    pub input: Input,
    /// Where it was found, shown under the title.
    pub origin: String,
    pub title: String,
    pub abbrev: String,
    /// `resource.id`.
    pub id: String,
    pub language: String,
    /// `provenance.source`: where it came from.
    pub source: String,
    /// The language (and the source and a book's credits) can be changed;
    /// SWORD modules keep their own. Title, short name and id always can.
    pub names_editable: bool,
    /// What the source itself says about its licence or rights, verbatim.
    pub stated_text: Option<String>,
    pub licence: LicenceEdit,
    pub file_name: String,
    /// Save it as a pack (`.sheafpack`, smaller) rather than a `.sheaf` file.
    pub pack: bool,
    /// Why it can't be converted, known before trying (encrypted, an unsupported kind).
    pub refused: Option<String>,
    /// Facts about the source, e.g. an EPUB's contents.
    pub info: Vec<String>,
    /// Books: credits, the edition's year, and which sections to keep.
    pub book: Option<BookEdit>,
    /// Bibles: the Bible to check the verse numbering against, if any
    /// ([`crate::reference`]).
    pub reference: Option<PathBuf>,
    /// Which Bible its Strong's numbers are compared with.
    pub strongs: StrongsRef,
}

/// What can be changed about a book before it is converted.
#[derive(Debug, Clone, PartialEq)]
pub struct BookEdit {
    /// One name per line.
    pub authors: String,
    pub translators: String,
    /// The year of the printed edition the text comes from.
    pub published: String,
    /// One per section of the book, in order: keep it?
    pub keep: Vec<bool>,
}

impl BookEdit {
    /// Tick or untick a section, and everything inside it.
    pub fn set(&mut self, sections: &[sheaf_import_epub::Section], i: usize, on: bool) {
        self.keep[i] = on;
        for j in i + 1..sections.len() {
            if sections[j].depth <= sections[i].depth {
                break;
            }
            self.keep[j] = on;
        }
    }
}

/// The names in a "one per line" field.
pub fn lines(s: &str) -> Vec<String> {
    s.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_string).collect()
}

/// A folder made for an unpacked zip, removed when dropped.
/// Which Bible a new Bible's Strong's numbers are compared with.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum StrongsRef {
    /// The best one there is ([`crate::reference::for_strongs`]: the BSB first).
    #[default]
    Default,
    /// Not compared.
    Off,
    /// This one.
    Chosen(PathBuf),
}

impl StrongsRef {
    /// The Bible to compare with, among these references.
    pub fn resolve<'a>(&self, refs: &'a [crate::reference::Reference]) -> Option<&'a crate::reference::Reference> {
        match self {
            StrongsRef::Default => crate::reference::for_strongs(refs),
            StrongsRef::Off => None,
            StrongsRef::Chosen(p) => refs.iter().find(|r| &r.path == p && r.strongs),
        }
    }
}

pub struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<TempDir> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir();
        for _ in 0..100 {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
            let p = base.join(format!("sheaf-convert-{}-{}-{nanos:x}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            match std::fs::create_dir(&p) {
                Ok(()) => return Ok(TempDir(p)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("couldn't make a temporary folder"))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Everything found in a batch of files and folders (one pick, or one drop).
#[derive(Default)]
pub struct Found {
    pub items: Vec<Item>,
    /// Paths that couldn't be used, with the reason.
    pub errors: Vec<String>,
    /// Unpacked zips; keep them as long as the items.
    pub temps: Vec<TempDir>,
}

/// Look at each path. ThML files picked together are the volumes of one
/// commentary, in name order.
pub fn find(paths: &[PathBuf]) -> Found {
    let mut f = Found::default();
    let mut thml = Vec::new();
    for p in paths {
        if p.is_file() && is_thml(p) {
            thml.push(p.clone());
            continue;
        }
        if let Err(e) = find_one(p, &mut f) {
            f.errors.push(format!("{}: {e}", display_name(p)));
        }
    }
    if !thml.is_empty() {
        thml.sort();
        f.items.push(thml_item(thml));
    }
    f
}

fn find_one(p: &Path, f: &mut Found) -> Result<(), String> {
    if p.is_dir() {
        return find_dir(p, f);
    }
    if !p.is_file() {
        return Err("not found".into());
    }
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "epub" => f.items.push(epub_item(p)?),
        "zip" => find_zip(p, f)?,
        "usfm" | "sfm" => return Err("choose the folder that holds the Bible's USFM files, not one file".into()),
        "conf" => return Err("choose the module's folder (the one holding mods.d), or its .zip".into()),
        "sheaf" => return Err("this is already a Sheaf file: add it to Barley or another Sheaf reader as it is".into()),
        "sheafpack" => return Err("this is a Sheaf pack: install it in Barley or another Sheaf reader as it is".into()),
        _ => return Err(unknown()),
    }
    Ok(())
}

fn unknown() -> String {
    "not something this converter knows: it takes EPUB books, SWORD modules (folder or .zip), USFM Bibles (folder or .zip) and ThML commentaries (.xml)".into()
}

fn find_dir(dir: &Path, f: &mut Found) -> Result<(), String> {
    if dir.join("mods.d").is_dir() {
        return sword_items(dir, &dir.display().to_string(), f);
    }
    if let Ok(files) = sheaf_import_usfm::usfm_files(dir)
        && !files.is_empty()
    {
        f.items.push(usfm_item(dir, files));
        return Ok(());
    }
    // a folder of books, or of a commentary's volumes
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
    entries.sort();
    let epubs: Vec<&PathBuf> = entries.iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("epub"))).collect();
    let thml: Vec<PathBuf> = entries.iter().filter(|p| is_thml(p)).cloned().collect();
    if epubs.is_empty() && thml.is_empty() {
        return Err("no SWORD module (mods.d), USFM files, EPUB books or ThML volumes in this folder".into());
    }
    for e in epubs {
        match epub_item(e) {
            Ok(i) => f.items.push(i),
            Err(err) => f.errors.push(format!("{}: {err}", display_name(e))),
        }
    }
    if !thml.is_empty() {
        f.items.push(thml_item(thml));
    }
    Ok(())
}

/// The largest zip we unpack, in bytes: far more than any Bible module.
const MAX_UNPACKED: u64 = 4 << 30;

fn find_zip(path: &Path, f: &mut Found) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(file).map_err(|e| format!("not a readable zip: {e}"))?;
    let names: Vec<String> = z.file_names().collect::<Result<Vec<_>, _>>().map_err(|e| format!("not a readable zip: {e}"))?.into_iter().map(|n| n.into_owned()).collect();
    let is_conf = |n: &str| {
        let n = n.replace('\\', "/");
        n.to_ascii_lowercase().ends_with(".conf") && n.split('/').rev().nth(1) == Some("mods.d")
    };
    let is_usfm = |n: &str| {
        let n = n.to_ascii_lowercase();
        n.ends_with(".usfm") || n.ends_with(".sfm")
    };
    if names.iter().any(|n| n == "mimetype") && !names.iter().any(|n| is_conf(n)) {
        // an EPUB with another ending
        f.items.push(epub_item(path)?);
        return Ok(());
    }
    if !names.iter().any(|n| is_conf(n) || is_usfm(n)) {
        return Err("this zip holds no SWORD module (mods.d) or USFM Bible".into());
    }
    let t = TempDir::new().map_err(|e| e.to_string())?;
    let mut total = 0u64;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        // never outside the folder: no absolute paths, no "..", no links
        let Some(rel) = e.enclosed_name() else { return Err(format!("refused: the zip names a file outside its folder ({:?})", e.name())) };
        if e.is_symlink() {
            continue;
        }
        let out = t.path().join(&rel);
        if e.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
        let left = MAX_UNPACKED.saturating_sub(total);
        let n = std::io::copy(&mut (&mut e).take(left + 1), &mut w).map_err(|e| format!("unpacking {}: {e}", rel.display()))?;
        total += n;
        if total > MAX_UNPACKED {
            return Err("refused: the zip unpacks to more than 4 GB".into());
        }
    }
    let label = display_name(path);
    // the folder holding mods.d, or the USFM files: the top, or one level down
    let mut dirs = vec![t.path().to_path_buf()];
    if let Ok(rd) = std::fs::read_dir(t.path()) {
        let mut subs: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect();
        subs.sort();
        dirs.extend(subs);
    }
    let result = if let Some(d) = dirs.iter().find(|d| d.join("mods.d").is_dir()) {
        sword_items(d, &label, f)
    } else if let Some((d, files)) = dirs.iter().find_map(|d| sheaf_import_usfm::usfm_files(d).ok().filter(|v| !v.is_empty()).map(|v| (d, v))) {
        let mut item = usfm_item(d, files);
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("bible");
        let stem = stem.strip_suffix("_usfm").unwrap_or(stem);
        name_usfm(&mut item, stem);
        item.origin = label;
        f.items.push(item);
        Ok(())
    } else {
        Err("found no SWORD module or USFM files after unpacking".into())
    };
    f.temps.push(t);
    result
}

pub fn display_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}

/// A ThML file: `.xml` or `.thml` whose start says `<ThML`.
fn is_thml(p: &Path) -> bool {
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext != "xml" && ext != "thml" {
        return false;
    }
    let mut head = vec![0; 4096];
    let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    String::from_utf8_lossy(&head[..n]).contains("<ThML")
}

/// A file name for the new file, as a pack: letters, digits, `-`, `_` and `.`.
pub fn file_name_for(name: &str) -> String {
    let s: String = name.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ') { c } else { '_' }).collect();
    let s = s.trim_matches(|c| matches!(c, '.' | ' ' | '_'));
    with_extension(if s.is_empty() { "resource" } else { s }, true)
}

/// The name with the extension for a pack (`.sheafpack`) or a `.sheaf`
/// file, in place of either one it had.
pub fn with_extension(name: &str, pack: bool) -> String {
    let lower = name.to_ascii_lowercase();
    let base = [".sheafpack", ".sheaf"].iter().find(|e| lower.ends_with(*e)).map_or(name, |e| &name[..name.len() - e.len()]);
    format!("{base}.{}", if pack { "sheafpack" } else { "sheaf" })
}

/// Lower-case letters, digits and dashes, for ids.
pub fn slug(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "resource".into() } else { s }
}

fn epub_item(path: &Path) -> Result<Item, String> {
    let book = sheaf_import_epub::read(path, &sheaf_import_epub::Options::default()).map_err(|e| e.to_string())?;
    let m = &book.meta;
    let words: usize = book.sections.iter().map(|s| s.runs.iter().map(|r| r.text.split_whitespace().count()).sum::<usize>()).sum();
    let mut info = vec![format!("{} sections, {} words; Bible references found: {}; notes: {}", book.sections.len(), words, book.stats.scripture, book.stats.notes)];
    if !m.authors.is_empty() {
        info.insert(0, format!("by {}", m.authors.join(", ")));
    }
    if !m.translators.is_empty() {
        info.insert(1.min(info.len()), format!("translated by {}", m.translators.join(", ")));
    }
    if book.stats.images > 0 {
        info.push(format!("{} images will be left out", book.stats.images));
    }
    let title = m.title.clone();
    Ok(Item {
        kind: Kind::Book,
        origin: path.display().to_string(),
        abbrev: sheaf_import_epub::default_abbrev(&title),
        id: sheaf_import_epub::default_id(m),
        language: m.language.clone(),
        source: m.identifier.clone().unwrap_or_default(),
        names_editable: true,
        stated_text: m.rights.clone().filter(|r| !r.trim().is_empty()),
        licence: LicenceEdit::new(None),
        file_name: file_name_for(&path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or(title.clone())),
        pack: true,
        title,
        refused: None,
        info,
        book: Some(BookEdit { authors: m.authors.join("\n"), translators: m.translators.join("\n"), published: String::new(), keep: vec![true; book.sections.len()] }),
        reference: None,
        strongs: StrongsRef::Default,
        input: Input::Epub { path: path.to_path_buf(), book: Arc::new(book) },
    })
}

fn usfm_item(dir: &Path, files: Vec<PathBuf>) -> Item {
    let mut item = Item {
        kind: Kind::Bible,
        origin: dir.display().to_string(),
        title: String::new(),
        abbrev: String::new(),
        id: String::new(),
        language: "en".into(),
        source: String::new(),
        names_editable: true,
        stated_text: None,
        licence: LicenceEdit::new(None),
        file_name: String::new(),
        pack: true,
        refused: None,
        info: vec![format!("{} book file{}", files.len(), if files.len() == 1 { "" } else { "s" })],
        book: None,
        reference: None,
        strongs: StrongsRef::Default,
        input: Input::Usfm { files },
    };
    name_usfm(&mut item, &display_name(dir));
    item
}

/// Names from a folder or zip name such as `eng-web` (eBible's style).
fn name_usfm(item: &mut Item, name: &str) {
    item.title = name.to_string();
    item.abbrev = name.rsplit(['-', '_']).next().unwrap_or(name).to_uppercase().chars().take(12).collect();
    item.id = format!("local.usfm.{}", slug(name));
    item.file_name = file_name_for(name);
    item.source = name.to_string();
    // eBible's ids start with an ISO 639-3 code
    if let Some((lang, _)) = name.split_once('-')
        && lang.len() == 3
        && lang.chars().all(|c| c.is_ascii_lowercase())
    {
        item.language = if lang == "eng" { "en".into() } else { lang.into() };
    }
}

fn thml_item(files: Vec<PathBuf>) -> Item {
    let first = files[0].file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // mhc1, mhc2, … → mhc
    let base = first.trim_end_matches(|c: char| c.is_ascii_digit());
    let base = if base.is_empty() { first.as_str() } else { base };
    let title = thml_title(&files[0]).unwrap_or_else(|| base.to_string());
    Item {
        kind: Kind::Commentary,
        origin: if files.len() == 1 { files[0].display().to_string() } else { format!("{} … ({} volumes)", files[0].display(), files.len()) },
        abbrev: base.to_uppercase().chars().take(12).collect(),
        id: format!("local.thml.{}", slug(base)),
        language: "en".into(),
        source: files.iter().map(|f| display_name(f)).collect::<Vec<_>>().join(", "),
        names_editable: true,
        stated_text: None,
        licence: LicenceEdit::new(None),
        file_name: file_name_for(base),
        pack: true,
        title,
        refused: None,
        info: vec![format!("{} volume file{}", files.len(), if files.len() == 1 { "" } else { "s" })],
        book: None,
        reference: None,
        strongs: StrongsRef::Default,
        input: Input::Thml { files },
    }
}

/// The `<DC.Title>` in a ThML head, if it's near the start.
fn thml_title(p: &Path) -> Option<String> {
    let mut head = vec![0; 16384];
    let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut head)).ok()?;
    let s = String::from_utf8_lossy(&head[..n]);
    let start = s.find("<DC.Title")?;
    let after = &s[start..];
    let open_end = after.find('>')? + 1;
    let close = after.find("</DC.Title>")?;
    let t = after.get(open_end..close)?.trim();
    (!t.is_empty() && !t.contains('<')).then(|| t.to_string())
}

#[cfg(feature = "sword")]
fn sword_items(root: &Path, label: &str, f: &mut Found) -> Result<(), String> {
    use crate::licence::Choice;
    let mods = sheaf_import_sword::modules(root).map_err(|e| e.to_string())?;
    if mods.is_empty() {
        return Err("mods.d holds no module .conf files".into());
    }
    for m in mods {
        let c = &m.conf;
        let drv = c.get("ModDrv").unwrap_or("").to_string();
        let declared = c.get("DistributionLicense").unwrap_or("").trim().to_string();
        let stated = sheaf_import_sword::spdx_for(&declared).map(str::to_string);
        let kind = if drv.contains("LD") {
            Kind::Dictionary
        } else if drv.contains("Com") {
            Kind::Commentary
        } else {
            Kind::Bible
        };
        let refused = if c.get("CipherKey").is_some() {
            Some("locked (an encrypted module): never converted".to_string())
        } else if drv.contains("GenBook") {
            Some("a general book module: not supported yet".to_string())
        } else if !(drv.contains("Text") || drv.contains("Com") || drv.contains("LD")) {
            Some(format!("an unknown kind of module ({drv:?})"))
        } else {
            None
        };
        let mut licence = LicenceEdit::new(stated);
        if licence.stated.is_none() {
            licence.choice = Choice::Unset;
        }
        let mut info = vec![];
        if let Some(v) = c.get("Version") {
            info.push(format!("version {v}"));
        }
        if let Some(l) = c.get("Lang") {
            info.push(format!("language {l}"));
        }
        if let Some(v) = c.get("Versification").filter(|v| *v != "KJV") {
            info.push(format!("{v} versification (only KJV is supported yet)"));
        }
        f.items.push(Item {
            kind,
            origin: label.to_string(),
            title: c.get("Description").unwrap_or(&c.name).to_string(),
            abbrev: c.name.clone(),
            id: format!("org.crosswire.{}", c.name.to_lowercase()),
            language: c.get("Lang").unwrap_or("en").to_string(),
            source: format!("https://www.crosswire.org/sword/modules/ModInfo.jsp?modName={}", c.name),
            names_editable: false,
            stated_text: Some(if declared.is_empty() { "no licence stated".into() } else { declared }),
            licence,
            file_name: file_name_for(&c.name),
            pack: true,
            refused,
            info: vec![info.join(", ")].into_iter().filter(|s| !s.is_empty()).collect(),
            book: None,
            reference: None,
            strongs: StrongsRef::Default,
            input: Input::Sword { module: m, split_verses: false },
        });
    }
    Ok(())
}

#[cfg(not(feature = "sword"))]
fn sword_items(_root: &Path, _label: &str, _f: &mut Found) -> Result<(), String> {
    Err("this copy of the converter was built without SWORD support".into())
}

/// SWORD libraries other Bible programs keep on this computer (Xiphos,
/// BibleTime, BibleDesktop and the like).
pub fn sword_libraries() -> Vec<PathBuf> {
    if !cfg!(feature = "sword") {
        return vec![];
    }
    let mut v = vec![];
    if let Some(h) = std::env::var_os("HOME") {
        let h = PathBuf::from(h);
        v.push(h.join(".sword"));
        v.push(h.join("Library/Application Support/Sword"));
    }
    if let Some(a) = std::env::var_os("APPDATA") {
        v.push(PathBuf::from(a).join("Sword"));
    }
    if let Some(a) = std::env::var_os("ALLUSERSPROFILE") {
        v.push(PathBuf::from(a).join("Application Data").join("Sword"));
    }
    v.push(PathBuf::from("/usr/share/sword"));
    v.push(PathBuf::from("/usr/local/share/sword"));
    v.retain(|p| p.join("mods.d").is_dir());
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(file_name_for("King James / 1611"), "King James _ 1611.sheafpack");
        assert_eq!(file_name_for("../.."), "resource.sheafpack");
        assert_eq!(with_extension("KJV.sheafpack", false), "KJV.sheaf");
        assert_eq!(with_extension("KJV.SHEAF", true), "KJV.sheafpack");
        assert_eq!(with_extension("KJV 1611", true), "KJV 1611.sheafpack");
        assert_eq!(slug("Abide in Christ!"), "abide-in-christ");
        let mut i = usfm_item(Path::new("/x/eng-web"), vec![]);
        name_usfm(&mut i, "eng-web");
        assert_eq!((i.abbrev.as_str(), i.id.as_str(), i.language.as_str()), ("WEB", "local.usfm.eng-web", "en"));
    }

    #[test]
    fn zip_outside_its_folder_is_refused() {
        let t = TempDir::new().unwrap();
        let p = t.path().join("evil.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        w.start_file("../mods.d/x.conf", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut w, b"[X]\n").unwrap();
        w.finish().unwrap();
        let f = find(std::slice::from_ref(&p));
        assert!(f.items.is_empty());
        assert!(f.errors[0].contains("outside"), "{:?}", f.errors);
        assert!(!t.path().parent().unwrap().join("mods.d/x.conf").exists());
    }

    #[test]
    fn unknown_files_say_what_is_taken() {
        let t = TempDir::new().unwrap();
        let p = t.path().join("notes.txt");
        std::fs::write(&p, "hello").unwrap();
        let f = find(&[p, t.path().join("missing.epub")]);
        assert_eq!(f.errors.len(), 2);
        assert!(f.errors[0].contains("EPUB books"));
        assert!(f.errors[1].contains("not found"));
    }
}
