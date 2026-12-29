//! Checking a converted Bible's verse numbering against a Bible the user
//! already has (the same check as `sheaf-conformance verse-shift`).
//!
//! The reference must use the KJV's numbering, the scheme converted Bibles
//! are mapped to, and be in the same language: the check compares words.

use std::path::{Path, PathBuf};

use sheaf_core::Resource;

/// Bibles the project library publishes that are good references, best first.
/// The library's ids are its own since 2026-12-29 (Barley's D47); the ones
/// before them are still found in libraries installed earlier.
const PREFERRED: &[&str] = &["org.barleybible.kjv", "org.ebible.eng-kjv2006", "org.barleybible.bsb", "com.bereanbible.bsb"];

/// The best references for Strong's numbers, best first: the BSB tags
/// nearly every word, the KJV about half of them (Sheaf's
/// `conformance/README.md` has the measurements).
const STRONGS_PREFERRED: &[&str] = &[
    "org.barleybible.bsb",
    "com.bereanbible.bsb",
    "org.barleybible.msb",
    "com.majoritybible.msb",
    "org.barleybible.kjv",
    "org.ebible.eng-kjv2006",
];

/// Strong's numbers are flagged when more than this share of verses agree
/// poorly with the reference (sound Bibles: 0.2 to 0.8% against the BSB;
/// ones with numbers on the wrong verses in the Psalms: 4%).
const STRONGS_POOR: f64 = 0.01;

/// The Barley project's root key (its key ceremony, 2026-12-21; fingerprint
/// `f74e 1994 5b45 42ea ed8f c6d8 7f12 27c7`), the same line Barley ships
/// with. A `.sheafpack` chosen as the reference must be signed by a key it
/// certifies: packs from the project library are.
pub const PROJECT_ROOT: &str = "sheaf-root ed25519 /XUhovTcDNJShmo3Yw2PgCjFuO3FzHYYaO9P/p61ZRw= Barley Project Root";

/// Is this file a signed pack (by its first bytes, whatever its name)?
pub fn is_pack(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 8];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut magic)).is_ok() && &magic == sheaf_pack::MAGIC
}

/// Where the desktop app keeps the Bibles installed from packs for the
/// check (they are offered again next time).
pub fn own_dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("SHEAF_CONVERT_REFERENCES") {
        return Some(PathBuf::from(d));
    }
    if let Some(d) = std::env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(d).join("sheaf-convert").join("references"));
    }
    if let Some(d) = std::env::var_os("XDG_DATA_HOME") {
        return Some(PathBuf::from(d).join("sheaf-convert").join("references"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/sheaf-convert/references"))
}

/// Verify a pack against the project's root and install it into `dir` as
/// `<resource id>.sheaf` (replacing an earlier copy of the same Bible), then
/// open it as a reference. Packs signed by anyone the root doesn't certify
/// are refused: the check would otherwise trust an unknown file's numbering.
/// A pack nobody signed is someone's own file, as a `.sheaf` file is (one
/// made here, for example): it is read where it is, and never the
/// reference for Strong's numbers.
pub fn from_pack(pack: &Path, dir: &Path) -> Result<Reference, String> {
    let name = pack.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // the user's own pack, nobody's signature: read where it is, as a .sheaf file would be
    if sheaf_pack::signature_count(pack).map_err(|e| format!("{name}: {e}"))? == 0 {
        return open(pack);
    }
    let trust = sheaf_pack::TrustStore::parse(PROJECT_ROOT).map_err(|e| format!("the project's root key: {e}"))?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let tmp = dir.join(format!(".installing-{}-{nanos:x}", std::process::id()));
    std::fs::create_dir(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let result = (|| {
        let file = tmp.join("pack.sheaf");
        sheaf_pack::install(pack, &file, &sheaf_pack::InstallOptions { trust: &trust, allow_unsigned: false, replace: false })
            .map_err(|e| format!("{name}: {e}. Only packs from the Barley project's library can be the reference"))?;
        let r = open(&file).map_err(|e| e.replace(&file.display().to_string(), &name))?;
        if r.id.is_empty() || !r.id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) || r.id.starts_with('.') {
            return Err(format!("{name}: its resource id {:?} can't be a file name", r.id));
        }
        let out = dir.join(format!("{}.sheaf", r.id));
        let record = |p: &Path| {
            let mut s = p.as_os_str().to_owned();
            s.push(".manifest.json");
            PathBuf::from(s)
        };
        for p in [record(&out), out.clone()] {
            if p.exists() {
                std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
        }
        std::fs::rename(&file, &out).map_err(|e| format!("{}: {e}", out.display()))?;
        std::fs::rename(record(&file), record(&out)).map_err(|e| format!("{}: {e}", out.display()))?;
        open(&out)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reference {
    pub path: PathBuf,
    pub id: String,
    pub abbrev: String,
    pub title: String,
    pub language: String,
    /// It can be the reference for Strong's numbers: it has them, and it
    /// was installed from a signed pack (by Barley, or here).
    pub strongs: bool,
}

impl Reference {
    pub fn label(&self) -> String {
        format!("{}: {}", self.abbrev, self.title)
    }
}

/// Open a file as a reference: a Bible with the KJV's numbering.
pub fn open(path: &Path) -> Result<Reference, String> {
    if is_pack(path) {
        return open_own_pack(path);
    }
    let r = Resource::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = |k: &str| r.meta(k).ok().flatten().unwrap_or_default();
    if meta("resource.profile") != "bible" {
        return Err(format!("{} isn't a Bible", path.display()));
    }
    if meta("resource.versification") != "bible.kjv" {
        return Err(format!("{} doesn't use the KJV's verse numbering, so it can't be the reference", path.display()));
    }
    let id = meta("resource.id");
    let mut record = path.as_os_str().to_owned();
    record.push(".manifest.json");
    let strongs = r.layer("strongs").ok().flatten().is_some() && PathBuf::from(record).is_file();
    Ok(Reference { path: path.to_path_buf(), abbrev: Some(meta("resource.abbreviation")).filter(|a| !a.is_empty()).unwrap_or_else(|| initials(&meta("resource.title")).unwrap_or_else(|| id.clone())), title: meta("resource.title"), language: meta("resource.language"), id, strongs })
}

/// A pack nobody signed (one made here), read where it is. It is never
/// the reference for Strong's numbers: that needs a signed pack.
fn open_own_pack(path: &Path) -> Result<Reference, String> {
    let meta = sheaf_pack::unsigned::read_meta(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let get = |k: &str| meta.get(k).cloned().unwrap_or_default();
    if get("resource.profile") != "bible" {
        return Err(format!("{} isn't a Bible", path.display()));
    }
    if get("resource.versification") != "bible.kjv" {
        return Err(format!("{} doesn't use the KJV's verse numbering, so it can't be the reference", path.display()));
    }
    let id = get("resource.id");
    Ok(Reference {
        path: path.to_path_buf(),
        abbrev: Some(get("resource.abbreviation")).filter(|a| !a.is_empty()).unwrap_or_else(|| initials(&get("resource.title")).unwrap_or_else(|| id.clone())),
        title: get("resource.title"),
        language: get("resource.language"),
        id,
        strongs: false,
    })
}

/// A reference to read: a `.sheaf` file as it is, or the user's own pack
/// unpacked beside the new file (removed again when dropped).
struct Readable {
    path: PathBuf,
    temporary: bool,
}

impl Drop for Readable {
    fn drop(&mut self) {
        if self.temporary {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn readable(reference: &Path, beside: &Path) -> Result<Readable, String> {
    if !is_pack(reference) {
        return Ok(Readable { path: reference.to_path_buf(), temporary: false });
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = beside.parent().unwrap_or(Path::new("."));
    let r = Readable { path: dir.join(format!(".reference-{}-{nanos:x}.sheaf", std::process::id())), temporary: true };
    sheaf_pack::unsigned::install_unsigned(reference, &r.path).map_err(|e| format!("{}: {e}", reference.display()))?;
    Ok(r)
}

/// "Berean Standard Bible" → "BSB", for a Bible with no short name (the
/// project library's BSB and MSB have none).
fn initials(title: &str) -> Option<String> {
    let words: Vec<&str> = title.split_whitespace().filter(|w| w.chars().next().is_some_and(char::is_alphabetic)).collect();
    (words.len() >= 2).then(|| words.iter().filter_map(|w| w.chars().next()).flat_map(char::to_uppercase).collect())
}

/// Where Barley keeps its library on this computer (as Barley decides it).
pub fn barley_library_dirs() -> Vec<PathBuf> {
    let mut v = vec![];
    if let Some(d) = std::env::var_os("BARLEY_LIBRARY") {
        v.push(PathBuf::from(d));
    }
    if let Some(d) = std::env::var_os("LOCALAPPDATA") {
        v.push(PathBuf::from(d).join("Barley").join("library"));
    }
    if let Some(d) = std::env::var_os("XDG_DATA_HOME") {
        v.push(PathBuf::from(d).join("barley").join("library"));
    }
    if let Some(h) = std::env::var_os("HOME") {
        v.push(PathBuf::from(h).join(".local/share/barley/library"));
    }
    v.retain(|d| d.is_dir());
    v.dedup();
    v
}

/// The Bibles Barley installed from signed packs (each has an install
/// record beside it; the user's own files, `personal-…`, have none) that can
/// be references, and those the converter installed from packs itself
/// ([`own_dir`]). The project's KJV and BSB come first.
pub fn installed() -> Vec<Reference> {
    let mut out: Vec<Reference> = vec![];
    for dir in barley_library_dirs().into_iter().chain(own_dir()) {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        for p in files {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let mut record = p.clone().into_os_string();
            record.push(".manifest.json");
            if !name.ends_with(".sheaf") || name.starts_with("personal-") || !PathBuf::from(record).is_file() {
                continue;
            }
            if let Ok(r) = open(&p)
                && !out.iter().any(|o| o.id == r.id)
            {
                out.push(r);
            }
        }
    }
    out.sort_by_key(|r| PREFERRED.iter().position(|p| *p == r.id).unwrap_or(PREFERRED.len()));
    out
}

/// The Bibles with the KJV's numbering among the `.sheaf` files in these
/// folders (Android: those chosen before, kept in the app's own folder).
pub fn in_dirs(dirs: &[PathBuf]) -> Vec<Reference> {
    let mut out: Vec<Reference> = vec![];
    for dir in dirs {
        let Ok(rd) = std::fs::read_dir(dir) else { continue };
        let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        for p in files {
            if let Ok(r) = open(&p)
                && !out.iter().any(|o| o.id == r.id)
            {
                out.push(r);
            }
        }
    }
    out.sort_by_key(|r| PREFERRED.iter().position(|p| *p == r.id).unwrap_or(PREFERRED.len()));
    out
}

/// The reference for Strong's numbers, if there is one: any language will
/// do, since the numbers name the original words.
pub fn for_strongs(refs: &[Reference]) -> Option<&Reference> {
    refs.iter().filter(|r| r.strongs).min_by_key(|r| STRONGS_PREFERRED.iter().position(|p| *p == r.id).unwrap_or(STRONGS_PREFERRED.len()))
}

/// `en`, `en-US` and `eng` are the same language here.
fn primary(lang: &str) -> String {
    let p = lang.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    if p == "eng" { "en".into() } else { p }
}

/// The best reference for a Bible in this language, if there is one.
pub fn best_for<'a>(refs: &'a [Reference], language: &str) -> Option<&'a Reference> {
    refs.iter().find(|r| primary(&r.language) == primary(language))
}

/// `Phil.1.16` → `Phil 1:16`.
pub fn pretty(r: &str) -> String {
    match r.rsplitn(3, '.').collect::<Vec<_>>()[..] {
        [v, c, b] => format!("{b} {c}:{v}"),
        _ => r.to_string(),
    }
}

/// What the check found, for the report: lines, and a warning if anything
/// needs a look.
pub struct Checked {
    pub lines: Vec<String>,
    pub warning: Option<String>,
}

/// Compare a converted Bible with the reference.
pub fn check(reference: &Path, bible: &Path) -> Result<Checked, String> {
    let rf = open(reference)?;
    let rd = readable(reference, bible)?;
    let (k, b) = (Resource::open(&rd.path).map_err(|e| e.to_string())?, Resource::open(bible).map_err(|e| e.to_string())?);
    let v = sheaf_core::bible::verse_shift(&k, &b).map_err(|e| e.to_string())?;
    let name = &rf.abbrev;
    if v.checked == 0 {
        return Ok(Checked {
            lines: vec![format!("Verse numbering: no verse could be compared with the {name}")],
            warning: Some(format!(
                "Its verse numbering couldn't be checked: none of its verses could be matched to the {name}'s numbering. It keeps its own numbers, so it won't line up verse by verse beside other Bibles."
            )),
        });
    }
    let mut lines = vec![format!(
        "Verse numbering checked against the {name}: {} verses compared{}, {} out of place",
        v.checked,
        if v.unmapped > 0 { format!(" ({} without a counterpart)", v.unmapped) } else { String::new() },
        if v.shifts.is_empty() { "none".to_string() } else { v.shifts.len().to_string() }
    )];
    for s in &v.shifts {
        lines.push(format!("  {} fits {} better ({:.0}% of words shared, against {:.0}% with its own verse)", pretty(&s.verse), pretty(&s.neighbour), 100.0 * s.fit_neighbour, 100.0 * s.fit_own));
    }
    let warning = (!v.shifts.is_empty()).then(|| {
        let shown: Vec<String> = v.shifts.iter().take(6).map(|s| pretty(&s.verse)).collect();
        let more = if v.shifts.len() > 6 { format!(" and {} more", v.shifts.len() - 6) } else { String::new() };
        format!(
            "{} verse{} fit{} a neighbouring verse of the {name} better than {}: {}{more}. A few can be real differences between translations (some print Phil 1:16-17 in the other order). Many mean this Bible is numbered differently from the KJV, and beside other Bibles it would show the wrong verses: see \"What was converted\".",
            v.shifts.len(),
            if v.shifts.len() == 1 { "" } else { "s" },
            if v.shifts.len() == 1 { "s" } else { "" },
            if v.shifts.len() == 1 { "its own" } else { "their own" },
            shown.join(", ")
        )
    });
    Ok(Checked { lines, warning })
}

/// Compare a converted Bible's Strong's numbers with the reference's, verse
/// by verse. `None` when the Bible has none.
pub fn check_strongs(reference: &Path, bible: &Path, language: &str) -> Result<Option<Checked>, String> {
    let rf = open(reference)?;
    let rd = readable(reference, bible)?;
    let (k, b) = (Resource::open(&rd.path).map_err(|e| e.to_string())?, Resource::open(bible).map_err(|e| e.to_string())?);
    if b.layer("strongs").map_err(|e| e.to_string())?.is_none() {
        return Ok(None);
    }
    let c = sheaf_core::bible::strongs_check(&k, &b).map_err(|e| e.to_string())?;
    let name = &rf.abbrev;
    if c.compared == 0 {
        return Ok(Some(Checked { lines: vec![format!("Strong's numbers: no verse could be compared with the {name}")], warning: None }));
    }
    let pct = |a: usize, n: usize| 100.0 * a as f64 / n.max(1) as f64;
    let same_language = best_for(std::slice::from_ref(&rf), language).is_some();
    let mut lines = vec![format!(
        "Strong's numbers checked against the {name}: {} verses compared, {:.1}% of their numbers found in the same verse there, {} verse{} agreeing poorly ({}){}",
        c.compared,
        pct(c.found, c.numbers),
        c.poor.len(),
        if c.poor.len() == 1 { "" } else { "s" },
        // a few in a whole Bible are under a tenth of a percent, never "0.0%"
        match pct(c.poor.len(), c.compared) {
            p if p > 0.0 && p < 0.1 => "under 0.1%".to_string(),
            p => format!("{p:.1}%"),
        },
        if same_language && c.words > 0 { format!("; {:.0}% of numbered words have the {name}'s number for the same word", pct(c.words_found, c.words)) } else { String::new() }
    )];
    let list = |v: &[String], max: usize| {
        let shown: Vec<String> = v.iter().take(max).map(|r| pretty(r)).collect();
        let more = if v.len() > max { format!(" and {} more", v.len() - max) } else { String::new() };
        format!("{}{more}", shown.join(", "))
    };
    if !c.poor.is_empty() {
        lines.push(format!("  fewer than half of their numbers in the {name}'s verse: {}", list(&c.poor, c.poor.len())));
    }
    if c.other_lexicon > 0 {
        lines.push(format!("  numbers from the other lexicon (Hebrew in the New Testament, or Greek in the Old): {} in {}", c.other_lexicon, list(&c.other_lexicon_verses, c.other_lexicon_verses.len())));
    }
    let mut problems = vec![];
    if c.poor.len() as f64 > STRONGS_POOR * c.compared as f64 {
        problems.push(format!(
            "{} verse{} ({:.1}%) {} numbers that are mostly not in the same verse of the {name}, such as {}. A few are normal (translations differ); this many usually means numbers on the wrong verse or the wrong words",
            c.poor.len(),
            if c.poor.len() == 1 { "" } else { "s" },
            pct(c.poor.len(), c.compared),
            if c.poor.len() == 1 { "has" } else { "have" },
            list(&c.poor, 4)
        ));
    }
    if c.other_lexicon > 0 {
        problems.push(format!("{} Hebrew numbers in the New Testament or Greek ones in the Old, such as in {}", c.other_lexicon, list(&c.other_lexicon_verses, 4)));
    }
    if same_language && c.words >= 1000 && c.words_found * 5 < c.words {
        problems.push(format!("only {:.0}% of numbered words have the {name}'s number for the same word (sound Bibles: 40 to 60%), so numbers may sit on neighbouring words", pct(c.words_found, c.words)));
    }
    let warning = (!problems.is_empty()).then(|| {
        format!(
            "Strong's numbers: {}. {:.0}% of its numbers were found in the same verse of the {name}. Word study and searching by Strong's number would show wrong results there: see \"What was converted\".",
            problems.join("; "),
            pct(c.found, c.numbers)
        )
    });
    Ok(Some(Checked { lines, warning }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, lang: &str) -> Reference {
        Reference { path: PathBuf::new(), id: id.into(), abbrev: id.into(), title: id.into(), language: lang.into(), strongs: false }
    }

    #[test]
    fn same_language_only() {
        let refs = [r("kjv", "en"), r("lut", "de")];
        assert_eq!(best_for(&refs, "eng").unwrap().id, "kjv");
        assert_eq!(best_for(&refs, "de-CH").unwrap().id, "lut");
        assert!(best_for(&refs, "fr").is_none());
        assert_eq!(pretty("Phil.1.16"), "Phil 1:16");
        assert_eq!(pretty("1John.5.7"), "1John 5:7");
        assert_eq!(initials("Berean Standard Bible").as_deref(), Some("BSB"));
        assert_eq!(initials("Majority Standard Bible").as_deref(), Some("MSB"));
        assert_eq!(initials("Bible"), None);
    }

    #[test]
    fn strongs_reference_choice() {
        use crate::source::StrongsRef;
        let tagged = |id: &str| Reference { path: PathBuf::from(id), strongs: true, ..r(id, "en") };
        let refs = [tagged("org.ebible.eng-kjv2006"), tagged("com.bereanbible.bsb"), r("plain", "en")];
        assert_eq!(StrongsRef::Default.resolve(&refs).unwrap().id, "com.bereanbible.bsb", "the BSB by default");
        let ours = [tagged("org.barleybible.kjv"), tagged("org.barleybible.bsb"), r("plain", "en")];
        assert_eq!(StrongsRef::Default.resolve(&ours).unwrap().id, "org.barleybible.bsb", "and by the library's own id");
        assert_eq!(StrongsRef::Chosen(PathBuf::from("org.ebible.eng-kjv2006")).resolve(&refs).unwrap().id, "org.ebible.eng-kjv2006");
        assert!(StrongsRef::Chosen(PathBuf::from("plain")).resolve(&refs).is_none(), "only a Bible with numbers");
        assert!(StrongsRef::Off.resolve(&refs).is_none());
    }
}
