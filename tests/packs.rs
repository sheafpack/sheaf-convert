//! A signed pack as the verse check's reference: verified against the
//! project's root built into the converter, installed, then used. Packs from
//! anyone else are refused, and nothing of them is kept.

mod common;

use std::path::{Path, PathBuf};

use common::{jude, temp};

use sheaf_convert::app::ConvertApp;
use sheaf_convert::convert;
use sheaf_convert::licence::Choice;
use sheaf_convert::reference;
use sheaf_convert::source;
use sheaf_pack::SecretKey;

/// A Jude with the KJV's numbering, converted to a `.sheaf` file.
fn bible(d: &Path) -> PathBuf {
    let mut r = source::find(&[jude(d, "eng-ref", false)]).items.remove(0);
    r.licence.choice = Choice::PublicDomain;
    r.pack = false;
    convert::run(&convert::job(&r, d, false).unwrap()).unwrap().path
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    v.sort();
    v
}

#[test]
fn packs_signed_by_anyone_else_are_refused() {
    let d = temp("packs-refused");
    let sheaf = bible(&d);
    let refs = d.join("references");

    // signed, but by a key the project's root never certified
    let stranger = SecretKey::generate("Someone's library").unwrap();
    let pack = d.join("jude.sheafpack");
    sheaf_pack::pack(&sheaf, &pack, 3, 1, &[&stranger]).unwrap();
    assert!(reference::is_pack(&pack));
    let e = reference::from_pack(&pack, &refs).unwrap_err();
    assert!(e.contains("not signed by any trusted key") && e.contains("Barley project's library"), "{e}");
    assert!(names(&refs).is_empty(), "{:?}", names(&refs));

    // nobody's signature: someone's own file, like a .sheaf file, read where
    // it is; never the reference for Strong's numbers
    let unsigned = d.join("unsigned.sheafpack");
    sheaf_pack::pack(&sheaf, &unsigned, 3, 1, &[]).unwrap();
    let own = reference::from_pack(&unsigned, &refs).unwrap();
    assert_eq!((own.path.as_path(), own.strongs), (unsigned.as_path(), false));
    assert!(names(&refs).is_empty(), "{:?}", names(&refs));

    // altered after signing
    let altered = d.join("altered.sheafpack");
    let mut bytes = std::fs::read(&pack).unwrap();
    let n = bytes.len();
    bytes[n - 10] ^= 1;
    std::fs::write(&altered, bytes).unwrap();
    assert!(reference::from_pack(&altered, &refs).is_err());
    assert!(names(&refs).is_empty(), "{:?}", names(&refs));

    // named like a pack, but isn't one: opened as a Sheaf file, and refused
    let fake = d.join("fake.sheafpack");
    std::fs::write(&fake, "not a pack").unwrap();
    assert!(!reference::is_pack(&fake));

    // the window says why, and the row keeps no reference
    let mut app = ConvertApp::phone();
    app.pack_dir = Some(refs.clone());
    app.add(vec![jude(&d, "eng-other", false)]);
    let before = app.references.len();
    for p in [&pack, &fake] {
        app.use_reference(0, p);
    }
    assert_eq!(app.notices.len(), 2, "{:?}", app.notices);
    assert!(app.notices[0].contains("not signed by any trusted key"), "{:?}", app.notices);
    assert!(app.rows[0].item.reference.is_none());
    assert_eq!(app.references.len(), before);
    // the pack chosen from elsewhere is left where it was
    assert!(pack.is_file());
}

/// The project library's KJV (`SHEAF_TEST_KJV_PACK`, a `.sheafpack` from
/// barley-bible.github.io/library): installed once, replaced when chosen
/// again, then offered as the reference.
#[test]
fn real_project_pack_is_installed() {
    let Some(pack) = std::env::var_os("SHEAF_TEST_KJV_PACK").map(PathBuf::from) else {
        eprintln!("skipped: needs SHEAF_TEST_KJV_PACK");
        return;
    };
    let d = temp("packs-real");
    let refs = d.join("references");
    let r = reference::from_pack(&pack, &refs).unwrap();
    assert_eq!((r.id.as_str(), r.language.as_str()), ("org.ebible.eng-kjv2006", "en"));
    assert_eq!(r.path, refs.join("org.ebible.eng-kjv2006.sheaf"));
    assert!(r.strongs, "a signed Bible with Strong's numbers can be their reference");
    assert_eq!(names(&refs), ["org.ebible.eng-kjv2006.sheaf", "org.ebible.eng-kjv2006.sheaf.manifest.json"]);
    let again = reference::from_pack(&pack, &refs).unwrap();
    assert_eq!(again, r);
    assert_eq!(names(&refs).len(), 2);

    // in the window: chosen for a row, and the pack's copy among the
    // references (as Android's picker leaves it) is removed
    let copied = refs.join("chosen.sheafpack");
    std::fs::copy(&pack, &copied).unwrap();
    let mut app = ConvertApp::phone();
    app.pack_dir = Some(refs.clone());
    app.add(vec![jude(&d, "eng-jude", false)]);
    app.use_reference(0, &copied);
    assert!(app.notices.is_empty(), "{:?}", app.notices);
    assert_eq!(app.rows[0].item.reference.as_deref(), Some(r.path.as_path()));
    assert_eq!(app.references, std::slice::from_ref(&r));
    assert!(!copied.exists());
    assert_eq!(reference::in_dirs(std::slice::from_ref(&refs)), [r]);
}
