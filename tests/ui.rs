//! The real window, driven headless: add a book, see that it needs a
//! licence, choose one, convert.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sheaf_convert::app::{ConvertApp, Status, setup};
use sheaf_convert::source::StrongsRef;

mod common;

fn harness(app: ConvertApp) -> Harness<'static, ConvertApp> {
    Harness::builder().with_size([900.0, 1400.0]).with_context_setup(setup).build_ui_state(|ui, app: &mut ConvertApp| app.show(ui), app)
}

fn wait_until_done(h: &mut Harness<'_, ConvertApp>) {
    let start = std::time::Instant::now();
    loop {
        h.step();
        if !h.state().busy() {
            h.run();
            return;
        }
        assert!(start.elapsed().as_secs() < 60, "still converting after a minute");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn add_choose_licence_convert() {
    let d = common::temp("ui");
    let epub = common::epub(&d, false);
    let out = common::temp("ui-out");
    let mut app = ConvertApp::new();
    app.add(vec![epub, d.join("notes.txt")]);
    app.out_dir = out.display().to_string();
    let mut h = harness(app);
    h.run();
    // the file it can't use says why
    h.get_by_label_contains("notes.txt: not found");
    // no licence yet: the item says so, and converting refuses
    h.get_by_label("no licence chosen");
    h.get_by_label("The book says: Public domain in the USA.");
    h.get_by_label("Convert 1 item").click();
    h.run();
    assert!(matches!(&h.state().rows[0].status, Status::Failed(e) if e.contains("licence")));
    h.get_by_label("choose a licence first");
    assert!(!out.join("Abide.sheafpack").exists());

    // another licence: a typed id is checked
    h.get_by_label("Another licence").click();
    h.run();
    h.get_by_label("SPDX id").click();
    h.run();
    h.get_by_label("SPDX id").type_text("Public Domain");
    h.run();
    h.get_by_label_contains("isn't an SPDX licence identifier");

    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    h.get_by_label("public domain");
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted") };
    assert_eq!(done.path, out.join("Abide.sheafpack"));
    let r = sheaf_core::Resource::open(common::unpacked(&done.path)).unwrap();
    assert_eq!(r.meta("license.spdx").unwrap().as_deref(), Some("LicenseRef-public-domain"));
    let saved = format!("Saved {}", done.path.display());
    h.get_by_label_contains(&saved);
    h.get_by_label("done");

    // finished items are unticked; converting again needs "replace"
    h.get_by_label("Abide in Christ").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    h.run();
    h.get_by_label_contains("Abide.sheafpack is already there");
    h.get_by_label("Replace files that are already there").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    assert!(matches!(h.state().rows[0].status, Status::Done(_)));
    h.get_by_label("Remove finished").click();
    h.run();
    assert!(h.state().rows.is_empty());
    h.get_by_label_contains("Drop files or folders here");
}

#[test]
fn locked_book_is_refused_on_adding() {
    let d = common::temp("ui-drm");
    let mut app = ConvertApp::new();
    app.add(vec![common::epub(&d, true)]);
    let mut h = harness(app);
    h.run();
    h.get_by_label_contains("locked.epub: this EPUB is locked with DRM");
    assert!(h.state().rows.is_empty());
}

/// A window that doesn't see this computer's Barley library.
fn app() -> ConvertApp {
    let mut app = ConvertApp::new();
    app.references.clear();
    app
}

#[test]
fn a_book_keeps_the_sections_ticked() {
    let d = common::temp("ui-book");
    let out = common::temp("ui-book-out");
    let mut app = app();
    app.add(vec![common::epub(&d, false)]);
    app.out_dir = out.display().to_string();
    let mut h = harness(app);
    h.run();
    // the row says so only once something is left out
    assert!(h.query_by_label_contains("Sections kept").is_none());
    h.get_by_label("Contents: 2 of 2 sections kept").click();
    h.run();
    h.get_by_label("All Ye That Have Come").click();
    h.run();
    h.get_by_label("Contents: 1 of 2 sections kept");
    h.get_by_label("Sections kept: 1 of 2");
    h.get_by_label("Year of the edition").click();
    h.run();
    h.get_by_label("Year of the edition").type_text("1895");
    h.run();
    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted: {}", if let Status::Failed(e) = &h.state().rows[0].status { e.as_str() } else { "" }) };
    assert!(done.report.contains(&"sections you left out: 1".to_string()), "{:?}", done.report);
    let r = sheaf_core::Resource::open(common::unpacked(&done.path)).unwrap();
    assert_eq!(r.meta("book.published").unwrap().as_deref(), Some("1895"));
    assert_eq!(r.meta("book.author").unwrap().as_deref(), Some("Andrew Murray"));
}

#[test]
fn a_bible_out_of_step_is_warned_about() {
    let d = common::temp("ui-bible");
    let out = common::temp("ui-bible-out");
    let mut r = sheaf_convert::source::find(&[common::jude(&d, "eng-ref", false)]).items.remove(0);
    r.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
    let reference = sheaf_convert::convert::run(&sheaf_convert::convert::job(&r, &out, false).unwrap()).unwrap().path;

    let mut app = app();
    app.add(vec![common::jude(&d, "eng-shifted", true)]);
    app.out_dir = out.display().to_string();
    let mut h = harness(app);
    h.run();
    h.get_by_label("Verse numbering: not checked (no Bible to compare with chosen)");
    h.get_by_label_contains("No Bible to compare with was found");
    // what "Choose a Bible file…" does once a file is picked
    h.state_mut().use_reference(0, &reference);
    h.run();
    h.get_by_label("Verse numbering: checked against the REF after converting");
    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted: {}", if let Status::Failed(e) = &h.state().rows[0].status { e.as_str() } else { "" }) };
    assert!(done.warning.is_some());
    h.get_by_label("done: see the warning");
    h.get_by_label_contains("2 verses fit a neighbouring verse of the REF better than their own");

    // a book isn't a Bible to compare with
    let book = common::epub(&d, false);
    h.state_mut().add(vec![book]);
    h.run();
    let n = h.state().notices.len();
    let made = sheaf_convert::convert::run(&{
        let mut b = sheaf_convert::source::find(&[common::epub(&d, false)]).items.remove(0);
        b.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
        sheaf_convert::convert::job(&b, &common::temp("ui-bible-book"), false).unwrap()
    })
    .unwrap()
    .path;
    h.state_mut().use_reference(0, &made);
    assert_eq!(h.state().notices.len(), n + 1);
}

/// The phone layout (Android): no folder to save in, and a done item is
/// sent to Barley or saved as a copy; removing it deletes the app's copy.
#[test]
fn phone_layout_sends_and_removes() {
    let d = common::temp("ui-phone");
    let out = common::temp("ui-phone-out");
    let mut app = ConvertApp::phone();
    app.add(vec![common::epub(&d, false)]);
    app.out_dir = out.display().to_string();
    let mut h = Harness::builder().with_size([412.0, 2000.0]).with_context_setup(setup).build_ui_state(|ui, app: &mut ConvertApp| app.show(ui), app);
    h.run();
    assert!(h.query_by_label("Save in").is_none());
    assert!(h.query_by_label_contains("or a path").is_none());
    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted") };
    let path = done.path.clone();
    h.get_by_label_contains("Converted: Abide.sheafpack");
    h.get_by_label("Send to Barley").click();
    h.run();
    h.get_by_label("Save a copy…").click();
    h.run();
    assert_eq!(h.state().sent, [path.clone(), path.clone()]);
    // converting again replaces the app's own copy
    h.get_by_label("Abide in Christ").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    assert!(matches!(h.state().rows[0].status, Status::Done(_)));
    h.get_by_label("Remove").click();
    h.run();
    assert!(h.state().rows.is_empty());
    assert!(!path.exists(), "the app's copy is deleted with its item");
}

/// A Bible converted here becomes one to compare the next ones with.
#[test]
fn a_converted_bible_is_offered_for_the_next() {
    let d = common::temp("ui-next");
    let out = common::temp("ui-next-out");
    let mut app = ConvertApp::phone();
    app.add(vec![common::jude(&d, "eng-ref", false), common::jude(&d, "eng-shifted", true)]);
    app.out_dir = out.display().to_string();
    app.rows[1].selected = false;
    for r in &mut app.rows {
        r.item.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
    }
    let mut h = harness(app);
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    assert_eq!(h.state().references.len(), 1);
    assert_eq!(h.state().rows[1].item.reference.as_ref(), Some(&h.state().references[0].path));
    h.get_by_label("Verse numbering: checked against the REF after converting");
}

/// A SWORD module's title, short name and id can be changed in the window
/// (`SHEAF_TEST_DATA` with CrossWire's ASV); its language stays the module's.
#[cfg(feature = "sword")]
#[test]
fn a_sword_module_can_be_renamed() {
    let Some(asv) = std::env::var_os("SHEAF_TEST_DATA").map(|d| std::path::PathBuf::from(d).join("sword-en/ASV/ASV.zip")).filter(|p| p.is_file()) else {
        eprintln!("skipped: needs SHEAF_TEST_DATA");
        return;
    };
    let mut app = app();
    app.add(vec![asv]);
    let mut h = harness(app);
    h.run();
    h.get_by_label("Licence, names and verse check").click();
    h.run();
    h.get_by_label("Short name").click();
    h.run();
    h.key_press(eframe::egui::Key::Backspace);
    h.get_by_label("Short name").type_text("1901");
    h.run();
    assert_eq!(h.state().rows[0].item.id, "org.crosswire.asv");
    // the id too, to keep two editions of one module side by side
    h.get_by_label("Resource id").click();
    h.run();
    h.key_press(eframe::egui::Key::End);
    h.get_by_label("Resource id").type_text("-1901");
    h.run();
    let item = &h.state().rows[0].item;
    assert_eq!(item.abbrev, "AS1901");
    assert_eq!(item.id, "org.crosswire.asv-1901");
    // its language isn't offered for changing
    assert!(h.query_by_label("Language").is_none());
}

/// Which Bible the Strong's numbers are checked against is chosen in the
/// window: the default, another one with numbers, or none; and a done
/// item offers its whole report to save.
#[test]
fn strongs_reference_is_chosen() {
    let d = common::temp("ui-strongs");
    let out = common::temp("ui-strongs-out");
    let g = |v: usize, i: usize| format!("G{}", 100 * v + i);
    // two Bibles with these numbers, standing in for ones from signed packs
    let mut refs = vec![];
    for (name, abbrev) in [("eng-one", "ONE"), ("eng-two", "TWO")] {
        let mut r = sheaf_convert::source::find(&[common::jude_tagged(&d, name, &g)]).items.remove(0);
        r.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
        let path = sheaf_convert::convert::run(&sheaf_convert::convert::job(&r, &common::temp(&format!("ui-strongs-{name}")), false).unwrap()).unwrap().path;
        refs.push(sheaf_convert::reference::Reference { path, id: format!("test.{name}"), abbrev: abbrev.into(), title: name.into(), language: "en".into(), strongs: true });
    }
    let mut app = app();
    app.references = refs;
    app.add(vec![common::jude_tagged(&d, "eng-new", &g)]);
    app.out_dir = out.display().to_string();
    app.rows[0].item.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
    let mut h = harness(app);
    h.run();
    h.get_by_label("Licence, names and verse check").click();
    h.run();
    h.get_by_label("ONE (the default)").click();
    h.run();
    h.get_by_label("TWO: eng-two (en)").click();
    h.run();
    assert_eq!(h.state().rows[0].item.strongs, StrongsRef::Chosen(h.state().references[1].path.clone()));
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted") };
    assert!(done.report.iter().any(|l| l.starts_with("Strong's numbers checked against the TWO")), "{:?}", done.report);
    h.get_by_label("Save the report…");

    // and none
    h.get_by_label("TWO: eng-two").click();
    h.run();
    h.get_by_label("Don't check").click();
    h.run();
    assert_eq!(h.state().rows[0].item.strongs, StrongsRef::Off);
    h.get_by_label("eng-new").click();
    h.get_by_label("Replace files that are already there").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted: {}", if let Status::Failed(e) = &h.state().rows[0].status { e.as_str() } else { "still waiting" }) };
    assert!(!done.report.iter().any(|l| l.starts_with("Strong's numbers checked")), "{:?}", done.report);
}

/// "Save as" chooses a pack or a `.sheaf` file, and the file name follows.
#[test]
fn save_as_a_pack_or_a_sheaf_file() {
    let d = common::temp("ui-format");
    let out = common::temp("ui-format-out");
    let mut app = app();
    app.add(vec![common::epub(&d, false)]);
    app.out_dir = out.display().to_string();
    app.rows[0].item.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
    let mut h = harness(app);
    h.run();
    h.get_by_label_contains("Saved as Abide.sheafpack");
    h.get_by_label_contains("Licence, names and contents").click();
    h.run();
    h.get_by_label_contains("A Sheaf file (.sheaf)").click();
    h.run();
    assert_eq!((h.state().rows[0].item.file_name.as_str(), h.state().rows[0].item.pack), ("Abide.sheaf", false));
    h.get_by_label_contains("A pack (.sheafpack)").click();
    h.run();
    assert_eq!(h.state().rows[0].item.file_name, "Abide.sheafpack");
    h.get_by_label("Convert 1 item").click();
    wait_until_done(&mut h);
    let Status::Done(done) = &h.state().rows[0].status else { panic!("not converted") };
    assert_eq!(done.path, out.join("Abide.sheafpack"));
    h.get_by_label_contains("unpacked)");
}
