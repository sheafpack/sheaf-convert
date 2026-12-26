//! Conversions through the same steps as the window: find, choose a licence,
//! make the job, run it. Small sources are made here; real modules are used
//! when `SHEAF_TEST_DATA` names a folder holding them (see README.md).

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};

use common::{epub, jude, jude_tagged, temp, usfm};

use sheaf_convert::convert;
use sheaf_convert::licence::Choice;
use sheaf_convert::source::{self, Kind};

fn meta(p: &Path, key: &str) -> Option<String> {
    sheaf_core::Resource::open(common::unpacked(p)).unwrap().meta(key).unwrap()
}

#[test]
fn epub_needs_a_licence_then_converts() {
    let d = temp("epub");
    let f = source::find(&[epub(&d, false)]);
    assert!(f.errors.is_empty(), "{:?}", f.errors);
    let mut item = f.items.into_iter().next().unwrap();
    assert_eq!((item.kind, item.title.as_str(), item.abbrev.as_str()), (Kind::Book, "Abide in Christ", "AC"));
    assert_eq!(item.stated_text.as_deref(), Some("Public domain in the USA."));
    // never guessed, even when the book states its rights
    let e = convert::job(&item, &d, false).err().unwrap();
    assert!(e.contains("licence"), "{e}");
    item.licence.choice = Choice::Personal;
    item.title = "Abide in Christ (mine)".into();
    let job = convert::job(&item, &d, false).unwrap();
    let done = convert::run(&job).unwrap();
    assert_eq!(done.path, d.join("Abide.sheafpack"));
    assert_eq!(meta(&done.path, "license.spdx").as_deref(), Some("LicenseRef-personal-copy"));
    assert_eq!(meta(&done.path, "license.permitted_uses").as_deref(), Some("display"));
    assert_eq!(meta(&done.path, "resource.title").as_deref(), Some("Abide in Christ (mine)"));
    assert!(done.report.iter().any(|l| l.contains("Bible references linked: 1")), "{:?}", done.report);
    assert!(!convert::temp_path(&done.path).exists());
    // a second time only with "replace"
    assert!(convert::job(&item, &d, false).err().unwrap().contains("already there"));
    convert::run(&convert::job(&item, &d, true).unwrap()).unwrap();
}

#[test]
fn drm_is_refused() {
    let d = temp("drm");
    let f = source::find(&[epub(&d, true)]);
    assert!(f.items.is_empty());
    assert!(f.errors[0].contains("DRM"), "{:?}", f.errors);
}

#[test]
fn usfm_folder_and_zip() {
    let d = temp("usfm");
    let dir = usfm(&d);
    let f = source::find(std::slice::from_ref(&dir));
    let mut item = f.items.into_iter().next().unwrap();
    assert_eq!((item.kind, item.abbrev.as_str(), item.id.as_str()), (Kind::Bible, "TEST", "local.usfm.eng-test"));
    item.licence.choice = Choice::Other;
    item.licence.spdx = "CC-BY-NC-4.0".into();
    item.licence.uses = sheaf_convert::licence::Uses::for_spdx("CC-BY-NC-4.0");
    let out = temp("usfm-out");
    let done = convert::run(&convert::job(&item, &out, false).unwrap()).unwrap();
    assert_eq!(meta(&done.path, "license.permitted_uses").as_deref(), Some("display,redistribute,modify,ai-ingest"));
    assert!(done.report[0].contains("verses 25"), "{:?}", done.report);

    // the same Bible zipped, as eBible.org gives it
    let zp = d.join("eng-test_usfm.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
    z.start_file("66-JUDtest.usfm", zip::write::SimpleFileOptions::default()).unwrap();
    z.write_all(&std::fs::read(dir.join("66-JUDtest.usfm")).unwrap()).unwrap();
    z.finish().unwrap();
    let f = source::find(&[zp]);
    assert_eq!(f.items.len(), 1, "{:?}", f.errors);
    assert_eq!(f.items[0].id, "local.usfm.eng-test");
    let unpacked = f.temps[0].path().to_path_buf();
    assert!(unpacked.is_dir());
    drop(f);
    assert!(!unpacked.exists(), "unpacked zips are removed");
}

#[test]
fn a_failed_conversion_leaves_nothing() {
    let d = temp("fail");
    let dir = usfm(&d);
    let f = source::find(&[dir]);
    let mut item = f.items.into_iter().next().unwrap();
    item.licence.choice = Choice::PublicDomain;
    item.input = source::Input::Usfm { files: vec![d.join("missing.usfm")] };
    let job = convert::job(&item, &d, false).unwrap();
    assert!(convert::run(&job).is_err());
    assert!(!job.out.exists());
    assert!(!convert::temp_path(&job.out).exists());
}

/// Real modules: `SHEAF_TEST_DATA` holds CrossWire's `sword-en/ASV/ASV.zip` and
/// `sword-dict/Easton/Easton.zip`, `sword-comm/MHCC/x` (MHCC.zip unpacked)
/// and CCEL's `ccel-henry/mhc1.xml`.
fn data(rel: &str) -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("SHEAF_TEST_DATA")?).join(rel);
    if p.exists() {
        Some(p)
    } else {
        eprintln!("skipped: {} is missing", p.display());
        None
    }
}

#[cfg(feature = "sword")]
#[test]
fn real_sword_modules() {
    let out = temp("sword");
    for (rel, kind) in [("sword-en/ASV/ASV.zip", Kind::Bible), ("sword-comm/MHCC/x", Kind::Commentary), ("sword-dict/Easton/Easton.zip", Kind::Dictionary)] {
        let Some(p) = data(rel) else { continue };
        let f = source::find(&[p]);
        assert!(f.errors.is_empty(), "{:?}", f.errors);
        let mut item = f.items.into_iter().next().unwrap();
        assert_eq!(item.kind, kind, "{rel}");
        assert_eq!(item.licence.choice, Choice::Stated, "{rel}: CrossWire states a plain licence");
        let done = convert::run(&convert::job(&item, &out, false).unwrap()).unwrap();
        eprintln!("{rel}: {:.1} MB {:?}", done.bytes as f64 / 1e6, done.report);
        assert_eq!(meta(&done.path, "license.permitted_uses").as_deref(), Some(sheaf_convert::licence::ALL_USES));
        // the user's own copy is display only
        item.licence.choice = Choice::Personal;
        item.file_name = format!("mine-{}", item.file_name);
        let done = convert::run(&convert::job(&item, &out, false).unwrap()).unwrap();
        assert_eq!(meta(&done.path, "license.spdx").as_deref(), Some("LicenseRef-personal-copy"));
        assert_eq!(meta(&done.path, "license.permitted_uses").as_deref(), Some("display"));
    }
}

#[test]
fn real_thml_commentary() {
    let Some(p) = data("ccel-henry/mhc1.xml") else { return };
    let f = source::find(&[p]);
    assert!(f.errors.is_empty(), "{:?}", f.errors);
    let mut item = f.items.into_iter().next().unwrap();
    assert_eq!(item.kind, Kind::Commentary);
    item.licence.choice = Choice::PublicDomain;
    let done = convert::run(&convert::job(&item, &temp("thml"), false).unwrap()).unwrap();
    eprintln!("{}: {:.1} MB {:?}", item.title, done.bytes as f64 / 1e6, done.report);
}

#[test]
fn book_edits() {
    let d = temp("book-edits");
    let mut item = source::find(&[epub(&d, false)]).items.remove(0);
    item.licence.choice = Choice::PublicDomain;
    let edit = item.book.as_mut().unwrap();
    assert_eq!(edit.authors, "Andrew Murray");
    edit.translators = "A. Translator\n\n  B. Translator ".into();
    edit.published = "1895".into();
    edit.keep[0] = false;
    let done = convert::run(&convert::job(&item, &d, false).unwrap()).unwrap();
    let r = sheaf_core::Resource::open(common::unpacked(&done.path)).unwrap();
    assert_eq!(r.meta("book.author").unwrap().as_deref(), Some("Andrew Murray"));
    assert_eq!(r.meta("book.translator").unwrap().as_deref(), Some("A. Translator; B. Translator"));
    assert_eq!(r.meta("book.published").unwrap().as_deref(), Some("1895"));
    assert!(done.report.contains(&"sections you left out: 1".to_string()), "{:?}", done.report);
    assert!(done.report[0].starts_with("1 sections"), "{:?}", done.report);
    // the Bible reference was in the section left out
    assert!(done.report[1].contains("Bible references linked: 0"), "{:?}", done.report);

    item.book.as_mut().unwrap().published = "about 1895".into();
    assert!(convert::job(&item, &d, true).err().unwrap().contains("year"));
    let edit = item.book.as_mut().unwrap();
    edit.published.clear();
    edit.keep.fill(false);
    assert!(convert::job(&item, &d, true).err().unwrap().contains("keep at least one"));
}

#[test]
fn kept_sections_keep_a_sound_outline() {
    use sheaf_import_epub::Section;
    let s = |t: &str, depth| Section { title: t.into(), depth, ..Default::default() };
    let all = [s("Front", 0), s("Part I", 0), s("Ch 1", 1), s("Ch 1a", 2), s("Part II", 0), s("Ch 2", 1)];
    let kept = convert::keep_sections(&all, &[false, false, true, true, false, true]).unwrap();
    let got: Vec<(&str, usize)> = kept.iter().map(|x| (x.title.as_str(), x.depth)).collect();
    assert_eq!(got, [("Ch 1", 0), ("Ch 1a", 1), ("Ch 2", 1)]);
    // unticking a part unticks what is inside it
    let mut e = source::BookEdit { authors: String::new(), translators: String::new(), published: String::new(), keep: vec![true; 6] };
    e.set(&all, 1, false);
    assert_eq!(e.keep, [true, false, false, false, true, true]);
}

/// Saved as a pack by default: far smaller, unsigned, and proven to unpack
/// as Barley unpacks the user's own files; or as a `.sheaf` file.
#[test]
fn saved_as_a_pack_or_a_sheaf_file() {
    let d = temp("formats");
    let out = temp("formats-out");
    let mut item = source::find(&[jude(&d, "eng-web", false)]).items.remove(0);
    item.licence.choice = Choice::PublicDomain;
    assert!(item.pack && item.file_name.ends_with(".sheafpack"), "{}", item.file_name);
    // a name typed with the other extension gets the chosen one
    item.file_name = "web.sheaf".into();
    let pack = convert::run(&convert::job(&item, &out, false).unwrap()).unwrap();
    assert_eq!(pack.path, out.join("web.sheafpack"));
    assert!(sheaf_pack::unsigned::is_pack(&pack.path));
    assert_eq!(sheaf_pack::signature_count(&pack.path).unwrap(), 0, "nobody's signature: Barley adds it as the user's own file");
    assert_eq!(sheaf_pack::unsigned::read_meta(&pack.path).unwrap().get("resource.id"), Some(&item.id));
    let unpacked = pack.unpacked.unwrap();
    assert!(pack.bytes * 3 < unpacked, "{} bytes packed, {unpacked} unpacked", pack.bytes);
    assert!(pack.summary.iter().any(|l| l.starts_with("Saved as: ") && l.contains("a pack nobody signed") && l.contains(&format!("{unpacked} bytes unpacked"))), "{:?}", pack.summary);

    item.pack = false;
    let file = convert::run(&convert::job(&item, &out, false).unwrap()).unwrap();
    assert_eq!((file.path.clone(), file.unpacked), (out.join("web.sheaf"), None));
    assert!(!sheaf_pack::unsigned::is_pack(&file.path));
    assert_eq!(std::fs::metadata(&file.path).unwrap().len(), unpacked, "the same content");
    let mut left: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, ["web.sheaf", "web.sheafpack"], "nothing left behind");
}

#[test]
fn verse_numbering_is_checked() {
    let d = temp("verses");
    let out = temp("verses-out");
    // the reference: a Jude with the KJV's numbering
    let mut r = source::find(&[jude(&d, "eng-ref", false)]).items.remove(0);
    r.licence.choice = Choice::PublicDomain;
    let reference = convert::run(&convert::job(&r, &out, false).unwrap()).unwrap().path;
    assert!(sheaf_pack::unsigned::is_pack(&reference), "a pack made here can be the reference");
    let refs = vec![sheaf_convert::reference::open(&reference).unwrap()];
    assert!(sheaf_convert::reference::open(&convert::run(&convert::job(&{
        let mut b = source::find(&[epub(&d, false)]).items.remove(0);
        b.licence.choice = Choice::PublicDomain;
        b
    }, &out, false).unwrap()).unwrap().path).is_err(), "a book is no reference");

    for (name, swap) in [("eng-good", false), ("eng-shifted", true)] {
        let mut item = source::find(&[jude(&d, name, swap)]).items.remove(0);
        item.licence.choice = Choice::PublicDomain;
        item.reference = sheaf_convert::reference::best_for(&refs, &item.language).map(|r| r.path.clone());
        assert!(item.reference.is_some());
        let done = convert::run(&convert::job(&item, &out, false).unwrap()).unwrap();
        let line = done.report.iter().find(|l| l.starts_with("Verse numbering")).unwrap();
        if swap {
            let w = done.warning.unwrap();
            assert!(w.starts_with("2 verses fit a neighbouring verse of the REF better than their own: Jude 1:11, Jude 1:12."), "{w}");
            assert!(line.contains("25 verses compared, 2 out of place"), "{line}");
            assert!(done.report.iter().any(|l| l.contains("Jude 1:11 fits Jude 1:12 better")), "{:?}", done.report);
        } else {
            assert!(done.warning.is_none(), "{:?}", done.warning);
            assert!(line.contains("25 verses compared, none out of place"), "{line}");
        }
    }
    let left: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with('.')).collect();
    assert!(left.is_empty(), "the reference pack, unpacked for the check, is removed again: {left:?}");
}

/// CrossWire's ASV against the project's KJV (`SHEAF_TEST_KJV`): the
/// conformance notes list two, Phil 1:16-17, printed in the other order.
#[cfg(feature = "sword")]
#[test]
fn real_asv_against_the_kjv() {
    let (Some(asv), Some(kjv)) = (data("sword-en/ASV/ASV.zip"), std::env::var_os("SHEAF_TEST_KJV").map(PathBuf::from)) else {
        eprintln!("skipped: needs SHEAF_TEST_DATA and SHEAF_TEST_KJV");
        return;
    };
    // `found` holds the unpacked module: keep it until the conversion is done
    let mut found = source::find(&[asv]);
    let mut item = found.items.remove(0);
    item.reference = Some(kjv);
    let done = convert::run(&convert::job(&item, &temp("asv-kjv"), false).unwrap()).unwrap();
    let w = done.warning.unwrap();
    assert!(w.starts_with("2 verses fit a neighbouring verse of the KJV better than their own: Phil 1:16, Phil 1:17."), "{w}");
}

/// Strong's numbers are checked against a tagged Bible after converting:
/// numbers on the wrong verse, and Hebrew ones in the New Testament, are a
/// warning; sound ones are only reported.
#[test]
fn strongs_numbers_are_checked() {
    let d = temp("strongs");
    let out = temp("strongs-out");
    let g = |v: usize, i: usize| format!("G{}", 100 * v + i);
    let convert = |name: &str, number: &dyn Fn(usize, usize) -> String, reference: Option<&Path>| {
        let mut item = source::find(&[jude_tagged(&d, name, number)]).items.remove(0);
        item.licence.choice = Choice::PublicDomain;
        let mut job = convert::job(&item, &out, false).unwrap();
        job.strongs_reference = reference.map(Path::to_path_buf);
        convert::run(&job).unwrap()
    };
    let reference = convert("eng-tagged", &g, None).path;
    // a Bible converted here can't be the reference unless installed from a signed pack
    assert!(!sheaf_convert::reference::open(&reference).unwrap().strongs);

    let good = convert("eng-good", &g, Some(&reference));
    assert!(good.warning.is_none(), "{:?}", good.warning);
    let line = done_line(&good, "Strong's numbers checked");
    assert!(line.contains("25 verses compared, 100.0% of their numbers found in the same verse there, 0 verses agreeing poorly"), "{line}");
    assert!(line.contains("100% of numbered words have the"), "{line}");

    // each verse with the numbers of the one before
    let shifted = convert("eng-shifted", &|v, i| g(v.max(2) - 1, i), Some(&reference));
    let w = shifted.warning.clone().unwrap();
    assert!(w.starts_with("Strong's numbers: 24 verses (96.0%) have numbers that are mostly not in the same verse of the "), "{w}");
    assert!(w.contains("such as Jude 1:2, Jude 1:3, Jude 1:4, Jude 1:5 and 20 more"), "{w}");
    assert!(shifted.report.iter().any(|l| l.contains("fewer than half of their numbers") && l.contains("Jude 1:25")), "{:?}", shifted.report);
    // the saved report: what was converted into what, the warning, every list whole
    let text = shifted.report_text();
    assert!(text.starts_with(&format!("Sheaf Converter {}\nFrom: ", env!("CARGO_PKG_VERSION"))), "{text}");
    for want in ["Short name: SHIFTED", "Resource id: local.usfm.eng-shifted", "Licence: LicenseRef-public-domain", "\n\nWarning:\nStrong's numbers: 24 verses", "Jude 1:2, Jude 1:3", "Jude 1:24, Jude 1:25\n"] {
        assert!(text.contains(want), "{want:?} not in {text}");
    }

    // Hebrew numbers in a New Testament verse
    let hebrew = convert("eng-hebrew", &|v, i| if v == 7 { format!("H{}", 100 * v + i) } else { g(v, i) }, Some(&reference));
    let w = hebrew.warning.unwrap();
    assert!(w.contains("4 Hebrew numbers in the New Testament or Greek ones in the Old, such as in Jude 1:7"), "{w}");
    // one poor verse in 25 is over 1% too
    assert!(w.contains("1 verse (4.0%) has numbers"), "{w}");

    // a Bible without numbers gets no line
    let mut plain = source::find(&[jude(&d, "eng-plain", false)]).items.remove(0);
    plain.licence.choice = Choice::PublicDomain;
    let mut job = convert::job(&plain, &out, false).unwrap();
    job.strongs_reference = Some(reference.clone());
    let done = convert::run(&job).unwrap();
    assert!(done.warning.is_none() && !done.report.iter().any(|l| l.starts_with("Strong's numbers checked")), "{:?}", done.report);
}

fn done_line<'a>(done: &'a convert::Done, start: &str) -> &'a str {
    done.report.iter().find(|l| l.starts_with(start)).unwrap_or_else(|| panic!("no {start:?} line in {:?}", done.report))
}

/// CrossWire's ASV against the project's BSB (`SHEAF_TEST_BSB`): its
/// numbers in the Psalms are often on the wrong verse (see Sheaf's
/// conformance notes), so the check warns. Its title, short name and id
/// can be changed.
#[cfg(feature = "sword")]
#[test]
fn real_asv_strongs_against_the_bsb() {
    let (Some(asv), Some(bsb)) = (data("sword-en/ASV/ASV.zip"), std::env::var_os("SHEAF_TEST_BSB").map(PathBuf::from)) else {
        eprintln!("skipped: needs SHEAF_TEST_DATA and SHEAF_TEST_BSB");
        return;
    };
    let mut found = source::find(&[asv]);
    let mut item = found.items.remove(0);
    item.title = "American Standard Version, 1901".into();
    item.abbrev = "ASV1901".into();
    item.id = "org.crosswire.asv-1901".into();
    let mut job = convert::job(&item, &temp("asv-bsb"), false).unwrap();
    job.strongs_reference = Some(bsb);
    let done = convert::run(&job).unwrap();
    let w = done.warning.clone().unwrap();
    assert!(w.starts_with("Strong's numbers: 1170 verses (3.8%) have numbers that are mostly not in the same verse of the BSB"), "{w}");
    assert!(done_line(&done, "Strong's numbers checked").contains("89.9% of their numbers found"), "{:?}", done.report);
    // what the module holds that isn't verse text is listed, place by place
    assert!(done.report.contains(&"left out: words of introductions outside a heading: 5919".to_string()), "{:?}", done.report);
    assert!(done.report.iter().any(|l| l.starts_with("  Psalms 119 (") && l.contains("ALEPH")), "{:?}", done.report);
    assert_eq!(meta(&done.path, "resource.abbreviation").as_deref(), Some("ASV1901"));
    assert_eq!(meta(&done.path, "resource.title").as_deref(), Some("American Standard Version, 1901"));
    assert_eq!(meta(&done.path, "resource.id").as_deref(), Some("org.crosswire.asv-1901"));
}
