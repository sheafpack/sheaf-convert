//! Running one conversion: the importer writes a file under a temporary
//! name, `sheaf-core` validates it, and only then is it given its name.

use std::path::{Path, PathBuf};

use crate::licence::Licence;
use crate::source::{Input, Item};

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
    /// Write over a file that is already there.
    pub replace: bool,
}

#[derive(Debug, Clone)]
pub struct Done {
    pub path: PathBuf,
    pub bytes: u64,
    /// What was converted, and anything left out or not linked.
    pub report: Vec<String>,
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
    let name = if name.to_ascii_lowercase().ends_with(".sheaf") { name.to_string() } else { format!("{name}.sheaf") };
    if !out_dir.is_dir() {
        return Err(format!("the folder to save in, {}, doesn't exist", out_dir.display()));
    }
    let out = out_dir.join(&name);
    if out.exists() && !replace {
        return Err(format!("{name} is already there: tick \"Replace files that are already there\" or change the file name"));
    }
    Ok(Job {
        input: item.input.clone(),
        licence,
        title,
        abbrev,
        id,
        language: need(&item.language, "language")?,
        source: if item.source.trim().is_empty() { "the owner's own file".into() } else { item.source.trim().to_string() },
        out,
        replace,
    })
}

/// Convert, validate, and put the file in place. Nothing is left behind on failure.
pub fn run(job: &Job) -> Result<Done, String> {
    if job.out.exists() && !job.replace {
        return Err(format!("{} is already there", job.out.display()));
    }
    let tmp = temp_path(&job.out);
    remove(&tmp)?;
    let result = write(job, &tmp).and_then(|report| {
        check(&tmp)?;
        Ok(report)
    });
    let report = match result {
        Ok(r) => r,
        Err(e) => {
            let _ = remove(&tmp);
            return Err(e);
        }
    };
    if job.out.exists() {
        remove(&job.out)?;
    }
    std::fs::rename(&tmp, &job.out).map_err(|e| format!("couldn't name the new file {}: {e}", job.out.display()))?;
    let bytes = std::fs::metadata(&job.out).map(|m| m.len()).unwrap_or(0);
    Ok(Done { path: job.out.clone(), bytes, report })
}

/// Where a file is written before it is checked: beside it, `NAME.converting`.
pub fn temp_path(out: &Path) -> PathBuf {
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    out.with_file_name(format!("{}.converting", name.trim_end_matches(".sheaf")))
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

fn some_list(label: &str, v: &[String], max: usize) -> Option<String> {
    if v.is_empty() {
        return None;
    }
    let more = if v.len() > max { format!(" … and {} more", v.len() - max) } else { String::new() };
    Some(format!("{label} ({}): {}{more}", v.len(), v[..v.len().min(max)].join(", ")))
}

fn write(job: &Job, out: &Path) -> Result<Vec<String>, String> {
    let l = &job.licence;
    match &job.input {
        Input::Epub { book, .. } => {
            let licence = sheaf_import_epub::Licence { spdx: l.spdx.clone(), permitted_uses: l.permitted_uses.clone(), notes: l.notes.clone(), attribution: None };
            let naming = sheaf_import_epub::Naming {
                id: Some(job.id.clone()),
                title: Some(job.title.clone()),
                abbrev: Some(job.abbrev.clone()),
                source: None,
                version: None,
                published: None,
            };
            let mut book = std::borrow::Cow::Borrowed(&**book);
            if book.meta.language != job.language {
                book.to_mut().meta.language = job.language.clone();
            }
            let w = sheaf_import_epub::write(&book, &licence, &naming, out).map_err(|e| e.to_string())?;
            let s = &book.stats;
            let mut r = vec![format!("{} sections, {} words", w.entries, w.words), format!("Bible references linked: {}; notes attached: {}", s.scripture, s.notes)];
            if s.notes_lost > 0 {
                r.push(format!("notes left out (nothing before them to attach to): {}", s.notes_lost));
            }
            if s.images > 0 {
                r.push(format!("images left out: {}", s.images));
            }
            r.extend(some_list("sections left out (only a heading)", &s.empty_sections, 6));
            if w.dead_links > 0 {
                r.push(format!("links left as plain text: {}", w.dead_links));
            }
            Ok(r)
        }
        #[cfg(feature = "sword")]
        Input::Sword { module, split_verses } => sword(module, *split_verses, l, out),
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
                    st.unmapped_chapters.iter().take(20).cloned().collect::<Vec<_>>().join(", ")
                ));
            }
            r.extend(some_list("files skipped", &st.skipped_files, 6));
            if !st.unknown_markers.is_empty() {
                r.push(format!("unknown markers (text kept): {}", st.unknown_markers.keys().cloned().collect::<Vec<_>>().join(" ")));
            }
            r.extend(some_list("text outside any verse", &st.text_outside_verses, 3));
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
            r.extend(some_list("cited references left without a link", &st.bad_refs, 4));
            r.extend(some_list("verses no section covers", &w.uncovered, 12));
            Ok(r)
        }
    }
}

#[cfg(feature = "sword")]
fn sword(m: &sheaf_import_sword::Module, split_verses: bool, l: &Licence, out: &Path) -> Result<Vec<String>, String> {
    use sheaf_import_sword::{Options, commentary, dictionary};
    let opt = Options { license: Some(l.spdx.clone()), license_notes: l.notes.clone(), permitted_uses: Some(l.permitted_uses.clone()), split_verses };
    let drv = m.conf.get("ModDrv").unwrap_or("");
    let mut r = vec![];
    if drv.contains("LD") {
        let (st, w) = dictionary::import(m, &opt, out).map_err(|e| e.to_string())?;
        r.push(format!("entries {}, words {}, links {}", w.entries, w.words, w.refs));
        if st.mixed > 0 {
            r.push(format!("empty entries left out: {}", st.mixed));
        }
        r.extend(some_list("references without a link", &st.bad_refs, 6));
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
            r.push(format!("verse markers: {} ({} refused)", st.markers, st.bad_markers.len()));
        }
        r.extend(some_list("references without a link", &st.bad_refs, 6));
        if !st.unknown_elements.is_empty() {
            r.push(format!("unknown markup (text kept): {}", st.unknown_elements.keys().cloned().collect::<Vec<_>>().join(" ")));
        }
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
        if !st.unknown_elements.is_empty() {
            r.push(format!("unknown markup (text kept): {}", st.unknown_elements.keys().cloned().collect::<Vec<_>>().join(" ")));
        }
    }
    Ok(r)
}
