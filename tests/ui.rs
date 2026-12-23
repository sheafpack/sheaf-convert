//! The real window, driven headless: add a book, see that it needs a
//! licence, choose one, convert.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sheaf_convert::app::{ConvertApp, Status, setup};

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
    assert!(!out.join("Abide.sheaf").exists());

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
    assert_eq!(done.path, out.join("Abide.sheaf"));
    let r = sheaf_core::Resource::open(&done.path).unwrap();
    assert_eq!(r.meta("license.spdx").unwrap().as_deref(), Some("LicenseRef-public-domain"));
    let saved = format!("Saved {}", done.path.display());
    h.get_by_label_contains(&saved);
    h.get_by_label("done");

    // finished items are unticked; converting again needs "replace"
    h.get_by_label("Abide in Christ").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    h.run();
    h.get_by_label_contains("Abide.sheaf is already there");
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
