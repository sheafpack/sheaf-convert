//! Running one conversion: the importer writes a file under a temporary
//! name, `sheaf-core` validates it, and only then is it given its name.

use std::path::{Path, PathBuf};

use crate::licence::Licence;
use crate::source::{BookEdit, Input, Item, lines};

/// Everything a conversion needs, taken from an [`Item`] when the user
/// presses Convert (so it can run on another thread).
#[derive(Clone)]
pub struct Job {
    pub input: Input,
    pub licence: Licence,
    pub title: String,
    pub abbrev: String,
    pub id: String,
    pub language: String,
    pub source: String,
    pub out: PathBuf,
    /// Save a pack (`out` is a `.sheafpack`) rather than a `.sheaf` file.
    pub pack: bool,
    /// Write over a file that is already there.
    pub replace: bool,
    pub book: Option<BookEdit>,
    /// Where it came from (a file name or path), for the report.
    pub origin: String,
    /// A Bible to check the verse numbering against.
    pub reference: Option<PathBuf>,
    /// A Bible to check Strong's numbers against (any language), if the
    /// new one has them ([`crate::reference::for_strongs`]).
    pub strongs_reference: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct Done {
    pub path: PathBuf,
    pub bytes: u64,
    /// A pack's size once unpacked (as a `.sheaf` file, in Barley).
    pub unpacked: Option<u64>,
    /// What was converted into what: names, licence, source (the saved
    /// report's opening).
    pub summary: Vec<String>,
    /// What was converted, and anything left out or not linked.
    pub report: Vec<String>,
    /// Something to look at before using the file (e.g. verses out of place).
    pub warning: Option<String>,
}

/// Check an item and make its job. Errors say what to fix.
pub fn job(item: &Item, out_dir: &Path, replace: bool) -> Result<Job, String> {
    if let Some(r) = &item.refused {
        return Err(r.clone());
    }
    let licence = item.licence.resolve()?;
    let need = |s: &str, what: &str| if s.trim().is_empty() { Err(format!("give it a {what}")) } else { Ok(s.trim().to_string()) };
    let title = need(&item.title, "title")?;
    let abbrev = need(&item.abbrev, "short name")?;
    let id = need(&item.id, "resource id")?;
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return Err(format!("the resource id {id:?} may only hold letters, digits, '.', '-' and '_'"));
    }
    let name = item.file_name.trim();
    if name.is_empty() || name.contains(['/', '\\', ':']) || name.starts_with('.') {
        return Err(format!("{name:?} isn't a file name"));
    }
    let name = crate::source::with_extension(name, item.pack);
    if !out_dir.is_dir() {
        return Err(format!("the folder to save in, {}, doesn't exist", out_dir.display()));
    }
    let out = out_dir.join(&name);
    if out.exists() && !replace {
        return Err(format!("{name} is already there: tick \"Replace files that are already there\" or change the file name"));
    }
    if let Some(b) = &item.book {
        if !b.keep.contains(&true) {
            return Err("every section is left out: keep at least one".into());
        }
        let y = b.published.trim();
        if !y.is_empty() && !(y.len() <= 4 && y.chars().all(|c| c.is_ascii_digit())) {
            return Err(format!("the edition's year should be a year, such as 1895, not {y:?}"));
        }
    }
    Ok(Job {
        book: item.book.clone(),
        origin: item.origin.clone(),
        reference: item.reference.clone(),
        strongs_reference: None,
        input: item.input.clone(),
        licence,
        title,
        abbrev,
        id,
        language: need(&item.language, "language")?,
        source: if item.source.trim().is_empty() { "the owner's own file".into() } else { item.source.trim().to_string() },
        out,
        pack: item.pack,
        replace,
    })
}

/// Convert, validate, and put the file in place. Nothing is left behind on failure.
pub fn run(job: &Job) -> Result<Done, String> {
    if job.out.exists() && !job.replace {
        return Err(format!("{} is already there", job.out.display()));
    }
    let tmp = temp_path(&job.out);
    let packing = pack_path(&job.out);
    remove(&tmp)?;
    remove(&packing)?;
    let result = write(job, &tmp).and_then(|report| {
        check(&tmp)?;
        Ok(report)
    });
    let mut report = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = remove(&tmp);
            return Err(e);
        }
    };
    // the checks read the new file before it is packed
    let mut warning = None;
    if let Some(r) = &job.reference {
        match crate::reference::check(r, &tmp) {
            Ok(c) => {
                report.extend(c.lines);
                warning = c.warning;
            }
            Err(e) => warning = Some(format!("The verse numbering couldn't be checked: {e}")),
        }
    }
    if let Some(r) = &job.strongs_reference {
        let w = match crate::reference::check_strongs(r, &tmp, &job.language) {
            Ok(Some(c)) => {
                report.extend(c.lines);
                c.warning
            }
            Ok(None) => None,
            Err(e) => Some(format!("Strong's numbers couldn't be checked: {e}")),
        };
        warning = match (warning, w) {
            (Some(a), Some(b)) => Some(format!("{a}\n\n{b}")),
            (a, b) => a.or(b),
        };
    }
    let unpacked = if job.pack {
        let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
        let packed = pack(&tmp, &packing);
        let _ = remove(&tmp);
        if let Err(e) = packed {
            let _ = remove(&packing);
            return Err(e);
        }
        Some(size)
    } else {
        None
    };
    let made = if job.pack { &packing } else { &tmp };
    if job.out.exists() {
        remove(&job.out)?;
    }
    std::fs::rename(made, &job.out).map_err(|e| format!("couldn't name the new file {}: {e}", job.out.display()))?;
    let bytes = std::fs::metadata(&job.out).map(|m| m.len()).unwrap_or(0);
    let l = &job.licence;
    let summary = vec![
        format!("Sheaf Converter {}", env!("CARGO_PKG_VERSION")),
        format!("From: {}", job.origin),
        match unpacked {
            Some(u) => format!("Saved as: {} (a pack nobody signed, {bytes} bytes; {u} bytes unpacked)", job.out.display()),
            None => format!("Saved as: {} ({bytes} bytes)", job.out.display()),
        },
        format!("Title: {}", job.title),
        format!("Short name: {}", job.abbrev),
        format!("Resource id: {}", job.id),
        format!("Language: {}", job.language),
        format!("Licence: {} (allows: {}){}", l.spdx, l.permitted_uses, l.notes.as_deref().map(|n| format!("; notes: {n}")).unwrap_or_default()),
    ];
    Ok(Done { path: job.out.clone(), bytes, unpacked, summary, report, warning })
}

impl Done {
    /// Everything about the conversion as text, to save beside the file:
    /// the window shortens long lists, this keeps them whole.
    pub fn report_text(&self) -> String {
        let mut out = self.summary.join("\n");
        if let Some(w) = &self.warning {
            out.push_str(&format!("\n\nWarning:\n{w}"));
        }
        out.push_str("\n\nWhat was converted:\n");
        for line in &self.report {
            out.push_str(line);
            out.push('\n');
        }
        out
    }
}

/// Where a file is written before it is checked: beside it, `NAME.converting`.
pub fn temp_path(out: &Path) -> PathBuf {
    beside(out, "converting")
}

/// Where the pack is made from it: `NAME.packing`.
pub fn pack_path(out: &Path) -> PathBuf {
    beside(out, "packing")
}

fn beside(out: &Path, ext: &str) -> PathBuf {
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let base = crate::source::with_extension(&name, false);
    out.with_file_name(format!("{}.{ext}", base.trim_end_matches(".sheaf")))
}

/// Pack a checked `.sheaf` file, unsigned (Barley adds it as the user's own
/// file), then prove the pack: it is unpacked as Barley will unpack it,
/// rebuilt from the reference schema and validated.
fn pack(sheaf: &Path, out: &Path) -> Result<(), String> {
    sheaf_pack::pack(sheaf, out, 19, 1, &[]).map_err(|e| format!("couldn't make the pack: {e}"))?;
    let proof = beside(out, "proof");
    let _ = remove(&proof);
    let r = sheaf_pack::unsigned::install_unsigned(out, &proof).map_err(|e| format!("the new pack failed its check: {e}"));
    let _ = remove(&proof);
    r
}

fn remove(p: &Path) -> Result<(), String> {
    match std::fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("couldn't remove {}: {e}", p.display())),
    }
}

/// The new file must open (hardened, as readers open it) and validate.
fn check(p: &Path) -> Result<(), String> {
    let r = sheaf_core::Resource::open(p).map_err(|e| format!("the new file doesn't open: {e}"))?;
    let problems = r.validate().map_err(|e| format!("the new file couldn't be checked: {e}"))?;
    if !problems.is_empty() {
        let shown: Vec<&str> = problems.iter().take(5).map(String::as_str).collect();
        return Err(format!("the new file failed its check ({} problems): {}", problems.len(), shown.join("; ")));
    }
    Ok(())
}

/// The sections ticked, with depths mended so none sits more than one
/// level below the one before (as the importer itself does).
pub fn keep_sections(sections: &[sheaf_import_epub::Section], keep: &[bool]) -> Result<Vec<sheaf_import_epub::Section>, String> {
    if keep.len() != sections.len() {
        return Err("the book's contents changed: add it again".into());
    }
    let mut out: Vec<_> = sections.iter().zip(keep).filter(|(_, k)| **k).map(|(s, _)| s.clone()).collect();
    if out.is_empty() {
        return Err("every section is left out: keep at least one".into());
    }
    out[0].depth = 0;
    let mut prev = 0;
    for s in &mut out {
        s.depth = s.depth.min(prev + 1);
        prev = s.depth;
    }
    Ok(out)
}

/// A labelled list, all of it: the window shortens long lines, the saved
/// report keeps everything.
fn some_list(label: &str, v: &[String]) -> Option<String> {
    if v.is_empty() {
        return None;
    }
    Some(format!("{label} ({}): {}", v.len(), v.join(", ")))
}

fn write(job: &Job, out: &Path) -> Result<Vec<String>, String> {
    let l = &job.licence;
    match &job.input {
        Input::Epub { book, .. } => {
            let licence = sheaf_import_epub::Licence { spdx: l.spdx.clone(), permitted_uses: l.permitted_uses.clone(), notes: l.notes.clone(), attribution: None };
            let mut naming = sheaf_import_epub::Naming {
                id: Some(job.id.clone()),
                title: Some(job.title.clone()),
                abbrev: Some(job.abbrev.clone()),
                source: None,
                version: None,
                published: None,
            };
            let mut book = (**book).clone();
            book.meta.language = job.language.clone();
            let mut left_out = 0;
            if let Some(e) = &job.book {
                book.meta.authors = lines(&e.authors);
                book.meta.translators = lines(&e.translators);
                naming.published = Some(e.published.trim().to_string()).filter(|y| !y.is_empty());
                left_out = e.keep.iter().filter(|k| !**k).count();
                book.sections = keep_sections(&book.sections, &e.keep)?;
            }
            let w = sheaf_import_epub::write(&book, &licence, &naming, out).map_err(|e| e.to_string())?;
            let s = &book.stats;
            let mut r = vec![format!("{} sections, {} words", w.entries, w.words), format!("Bible references linked: {}; notes: {}", w.refs, w.footnotes)];
            if left_out > 0 {
                r.push(format!("sections you left out: {left_out}"));
            }
            if s.notes_lost > 0 {
                r.push(format!("notes left out (nothing before them to attach to): {}", s.notes_lost));
            }
            if s.images > 0 {
                r.push(format!("images left out: {}", s.images));
            }
            r.extend(some_list("sections left out (only a heading)", &s.empty_sections));
            if w.dead_links > 0 {
                r.push(format!("links left as plain text: {}", w.dead_links));
            }
            Ok(r)
        }
        #[cfg(feature = "sword")]
        Input::Sword { module, split_verses } => sword(module, *split_verses, l, job, out),
        Input::Usfm { files } => {
            let meta = sheaf_import_usfm::Meta {
                id: job.id.clone(),
                title: job.title.clone(),
                abbreviation: job.abbrev.clone(),
                language: job.language.clone(),
                license_spdx: l.spdx.clone(),
                license_notes: l.notes.clone(),
                attribution: None,
                permitted_uses: l.permitted_uses.clone(),
                source: job.source.clone(),
                revision: "unknown".into(),
                scheme_slug: job.id.rsplit('.').next().unwrap_or(&job.id).to_lowercase(),
                ref_map: vec![],
                drop_strongs: None,
            };
            let st = sheaf_import_usfm::import(files, &meta, out).map_err(|e| e.to_string())?;
            let mut r = vec![
                format!("books {}, chapters {}, verses {} ({} empty), words {}", st.books, st.chapters, st.verses, st.empty_verses, st.tokens),
                format!("Strong's numbers {}, footnotes {}, cross-references {}, headings {}", st.strongs, st.footnotes, st.crossrefs, st.headings),
                format!("verse numbering: {}", st.versification),
            ];
            if !st.unmapped_chapters.is_empty() {
                r.push(format!(
                    "{} verses matched to the KJV's numbering; these chapters are numbered differently and keep their own numbers: {}",
                    st.mapped_verses,
                    st.unmapped_chapters.join(", ")
                ));
            }
            r.extend(some_list("files skipped", &st.skipped_files));
            if !st.unknown_markers.is_empty() {
                r.push(format!("unknown markers (text kept): {}", st.unknown_markers.keys().cloned().collect::<Vec<_>>().join(" ")));
            }
            r.extend(some_list("text outside any verse", &st.text_outside_verses));
            Ok(r)
        }
        Input::Thml { files } => {
            let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
            let (entries, st) = sheaf_import_commentary::thml::read(&paths, &[]).map_err(|e| e.to_string())?;
            let mut meta: Vec<(String, String)> = [
                ("resource.id", job.id.as_str()),
                ("resource.version", "unknown"),
                ("resource.title", &job.title),
                ("resource.abbreviation", &job.abbrev),
                ("resource.language", &job.language),
                ("license.spdx", &l.spdx),
                ("license.permitted_uses", &l.permitted_uses),
                ("provenance.source", &job.source),
                ("provenance.revision", "unknown"),
                ("provenance.converter", concat!("sheaf-convert ", env!("CARGO_PKG_VERSION"))),
                ("text.direction", "ltr"),
                ("text.normalization", "source"),
            ]
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .to_vec();
            if let Some(n) = &l.notes {
                meta.push(("license.notes".into(), n.clone()));
            }
            let slug = job.id.rsplit('.').next().unwrap_or(&job.id).to_ascii_lowercase();
            let w = sheaf_import_commentary::write(&entries, &meta, &slug, out).map_err(|e| e.to_string())?;
            let mut r = vec![format!("sections {}, entries {}, words {}, references {}, footnotes {}", st.sections, w.entries, w.words, w.refs, w.footnotes)];
            if !st.rights.is_empty() {
                r.push(format!("rights stated in the files: {}", st.rights.join(" | ")));
            }
            r.extend(some_list("cited references left without a link", &st.bad_refs));
            r.extend(some_list("verses no section covers", &w.uncovered));
            Ok(r)
        }
    }
}

#[cfg(feature = "sword")]
fn sword(m: &sheaf_import_sword::Module, split_verses: bool, l: &Licence, job: &Job, out: &Path) -> Result<Vec<String>, String> {
    use sheaf_import_sword::{Options, commentary, dictionary};
    let opt = Options {
        license: Some(l.spdx.clone()),
        license_notes: l.notes.clone(),
        permitted_uses: Some(l.permitted_uses.clone()),
        split_verses,
        title: Some(job.title.clone()),
        abbreviation: Some(job.abbrev.clone()),
        id: Some(job.id.clone()),
    };
    let drv = m.conf.get("ModDrv").unwrap_or("");
    let mut r = vec![];
    if drv.contains("LD") {
        let (st, w) = dictionary::import(m, &opt, out).map_err(|e| e.to_string())?;
        r.push(format!("entries {}, words {}, links {}", w.entries, w.words, w.refs));
        if st.mixed > 0 {
            r.push(format!("empty entries left out: {}", st.mixed));
        }
        r.extend(some_list("references without a link", &st.bad_refs));
        if w.dead_links > 0 {
            r.push(format!("links to entries that don't exist (kept as text): {}", w.dead_links));
        }
        if !st.unknown_elements.is_empty() {
            r.push(format!("unknown markup (text kept): {}", st.unknown_elements.keys().cloned().collect::<Vec<_>>().join(" ")));
        }
    } else if drv.contains("Com") {
        let st = commentary::import(m, &opt, out).map_err(|e| e.to_string())?;
        r.push(format!("entries {}, words {}, references {}, footnotes {}", st.entries, st.words, st.refs, st.footnotes));
        r.push(format!("verses in no entry (of the books covered): {}", st.uncovered));
        if split_verses {
            r.push(format!("verse markers: {} ({} refused, kept as text)", st.markers, st.bad_markers.len()));
            r.extend(some_list("verse markers refused", &st.bad_markers));
        }
        r.extend(some_list("references without a link", &st.bad_refs));
        if !st.unknown_elements.is_empty() {
            r.push(format!("unknown markup (text kept): {}", st.unknown_elements.keys().cloned().collect::<Vec<_>>().join(" ")));
        }
        r.extend(left_out(&st.left_out));
    } else {
        if split_verses {
            return Err("splitting at verse markers is for commentaries".into());
        }
        let st = sheaf_import_sword::import(m, &opt, out).map_err(|e| e.to_string())?;
        r.push(format!("books {}, verses {} ({} empty), words {}", st.books, st.verses, st.empty_verses, st.tokens));
        r.push(format!("Strong's numbers {}, notes {}, headings {}", st.strongs, st.notes, st.headings));
        r.push(format!("verse numbering: {}", st.versification));
        if st.spaces_added > 0 {
            r.push(format!("spaces added between words only a note separated: {}", st.spaces_added));
        }
        if st.numbers_moved > 0 {
            r.push(format!("Strong's numbers the module put on punctuation alone (such as the apostrophe of \"fathers' house\"), given to the next word: {}", st.numbers_moved));
        }
        if !st.unknown_elements.is_empty() {
            r.push(format!("unknown markup (text kept): {}", st.unknown_elements.keys().cloned().collect::<Vec<_>>().join(" ")));
        }
        r.extend(left_out(&st.left_out));
        if !st.verses_split.is_empty() {
            r.push(format!("verses whose text the module put at the start of the next verse, moved back: {}", st.verses_split.join(", ")));
        }
        for (what, n) in &st.mended {
            r.push(format!("mended in the module's markup: {what}: {n}"));
        }
        if !st.intros_left_out.is_empty() {
            r.push(format!("introductions left out (their text outside a heading isn't verse text), in {} places:", st.intros_left_out.len()));
            for (place, words, start) in &st.intros_left_out {
                r.push(format!("  {place} ({words} word{}): {start}…", if *words == 1 { "" } else { "s" }));
            }
        }
    }
    Ok(r)
}

/// What an importer left out, by kind.
#[cfg(feature = "sword")]
fn left_out(counts: &std::collections::BTreeMap<&'static str, usize>) -> Vec<String> {
    counts.iter().map(|(what, n)| format!("left out: {what}: {n}")).collect()
}
