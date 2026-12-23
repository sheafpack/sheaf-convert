//! Conversions through the same steps as the window: find, choose a licence,
//! make the job, run it. Small sources are made here; real modules are used
//! when `SHEAF_TEST_DATA` names a folder holding them (see README.md).

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};

use common::{epub, temp, usfm};

use sheaf_convert::convert;
use sheaf_convert::licence::Choice;
use sheaf_convert::source::{self, Kind};

fn meta(p: &Path, key: &str) -> Option<String> {
    sheaf_core::Resource::open(p).unwrap().meta(key).unwrap()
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
    assert_eq!(done.path, d.join("Abide.sheaf"));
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
