//! Screenshots of the window, for looking at after UI changes:
//!
//!     SHOT_DIR=/tmp/shots SHEAF_TEST_DATA=… cargo test --release --test shots -- --ignored
//!
//! Renders with wgpu (a software Vulkan such as lavapipe will do).

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sheaf_convert::app::{ConvertApp, setup};

mod common;

fn save(h: &mut Harness<'_, ConvertApp>, name: &str) {
    let dir = std::path::PathBuf::from(std::env::var_os("SHOT_DIR").expect("set SHOT_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    let img = h.render().expect("rendering needs a wgpu adapter");
    let p = dir.join(format!("{name}.png"));
    img.save(&p).unwrap();
    eprintln!("wrote {}", p.display());
}

fn harness(app: ConvertApp, theme: egui::Theme) -> Harness<'static, ConvertApp> {
    harness_sized(app, theme, 760.0)
}

fn harness_sized(app: ConvertApp, theme: egui::Theme, height: f32) -> Harness<'static, ConvertApp> {
    Harness::builder()
        .with_size([900.0, height])
        .with_pixels_per_point(1.25)
        .with_theme(theme)
        .wgpu()
        .with_context_setup(setup)
        .build_ui_state(|ui, app: &mut ConvertApp| app.show(ui), app)
}

#[test]
#[ignore]
fn shots() {
    let mut h = harness(ConvertApp::new(), egui::Theme::Light);
    h.run();
    save(&mut h, "1-empty");

    let d = common::temp("shots");
    let mut paths = vec![common::epub(&d, false), common::usfm(&d)];
    if let Some(data) = std::env::var_os("SHEAF_TEST_DATA") {
        paths.push(std::path::PathBuf::from(data).join("sword-en/ASV/ASV.zip"));
    }
    paths.push(d.join("notes.txt"));
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let mut app = ConvertApp::new();
        app.add(paths.clone());
        let mut h = harness(app, theme);
        h.run();
        save(&mut h, &format!("2-added-{theme:?}"));
    }
    let mut app = ConvertApp::new();
    app.add(paths.clone());
    let mut h = harness_sized(app, egui::Theme::Light, 2400.0);
    h.run();
    save(&mut h, "2-added-tall");

    let mut app = ConvertApp::new();
    app.add(vec![paths[0].clone()]);
    app.out_dir = common::temp("shots-out").display().to_string();
    let mut h = harness(app, egui::Theme::Light);
    h.run();
    h.get_by_label("Another licence").click();
    h.run();
    h.get_by_label("SPDX id").click();
    h.run();
    h.get_by_label("SPDX id").type_text("CC-BY-NC-SA-4.0");
    h.run();
    save(&mut h, "3-other-licence");
    h.get_by_label("Convert 1 item").click();
    h.step();
    let start = std::time::Instant::now();
    while h.state().busy() && start.elapsed().as_secs() < 60 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run_steps(30);
    h.get_by_label("What was converted").click();
    h.run_steps(30);
    save(&mut h, "4-done");

    // a book's contents, one section left out
    let mut app = ConvertApp::new();
    app.add(vec![paths[0].clone()]);
    let mut h = harness_sized(app, egui::Theme::Light, 1700.0);
    h.run();
    h.get_by_label("Contents: 2 of 2 sections kept").click();
    h.run_steps(30);
    h.get_by_label("All Ye That Have Come").click();
    h.run_steps(30);
    save(&mut h, "5-contents");

    // a Bible one verse out of step, checked against another
    let out = common::temp("shots-bible");
    let mut r = sheaf_convert::source::find(&[common::jude(&d, "eng-ref", false)]).items.remove(0);
    r.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
    let reference = sheaf_convert::convert::run(&sheaf_convert::convert::job(&r, &out, false).unwrap()).unwrap().path;
    let mut app = ConvertApp::new();
    app.add(vec![common::jude(&d, "eng-shifted", true)]);
    app.out_dir = out.display().to_string();
    app.use_reference(0, &reference);
    let mut h = harness_sized(app, egui::Theme::Light, 1700.0);
    h.run();
    save(&mut h, "6-verse-check");
    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    h.get_by_label("Convert 1 item").click();
    h.step();
    let start = std::time::Instant::now();
    while h.state().busy() && start.elapsed().as_secs() < 60 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run_steps(30);
    h.get_by_label("What was converted").click();
    h.run_steps(30);
    save(&mut h, "7-verse-warning");

    // Strong's numbers one verse off, against a tagged Bible
    let g = |v: usize, i: usize| format!("G{}", 100 * v + i);
    let mut t = sheaf_convert::source::find(&[common::jude_tagged(&d, "eng-tagged", &g)]).items.remove(0);
    t.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
    let tagged = sheaf_convert::convert::run(&sheaf_convert::convert::job(&t, &out, false).unwrap()).unwrap().path;
    let mut app = ConvertApp::new();
    app.references = vec![sheaf_convert::reference::Reference { strongs: true, abbrev: "BSB".into(), ..sheaf_convert::reference::open(&tagged).unwrap() }];
    app.add(vec![common::jude_tagged(&d, "eng-strongs-off", &|v, i| g(v.max(2) - 1, i))]);
    app.out_dir = out.display().to_string();
    let mut h = harness_sized(app, egui::Theme::Light, 1700.0);
    h.run();
    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    save(&mut h, "11-strongs-check");
    h.get_by_label("Convert 1 item").click();
    h.step();
    let start = std::time::Instant::now();
    while h.state().busy() && start.elapsed().as_secs() < 60 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run_steps(30);
    h.get_by_label("What was converted").click();
    h.run_steps(30);
    save(&mut h, "12-strongs-warning");

    // a SWORD module's report: what is left out, shortened on screen
    if let Some(asv) = paths.iter().find(|p| p.extension().is_some_and(|e| e == "zip")) {
        let mut app = ConvertApp::new();
        app.add(vec![asv.clone()]);
        app.out_dir = common::temp("shots-asv").display().to_string();
        app.rows[0].item.licence.choice = sheaf_convert::licence::Choice::PublicDomain;
        let mut h = harness_sized(app, egui::Theme::Light, 2400.0);
        h.run();
        h.get_by_label("Convert 1 item").click();
        h.step();
        let start = std::time::Instant::now();
        while h.state().busy() && start.elapsed().as_secs() < 300 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        h.run_steps(30);
        h.get_by_label("What was converted").click();
        h.run_steps(30);
        save(&mut h, "13-sword-report");
        // its names, the id among them
        let mut app = ConvertApp::new();
        app.add(vec![asv.clone()]);
        let mut h = harness_sized(app, egui::Theme::Light, 1400.0);
        h.run();
        h.get_by_label("Licence, names and verse check").click();
        h.run();
        save(&mut h, "14-sword-names");
    }

    // the phone layout (Android), at a phone's size and scale
    let phone = |app: ConvertApp| {
        Harness::builder()
            .with_size([412.0, 915.0])
            .with_pixels_per_point(2.625)
            .with_theme(egui::Theme::Light)
            .wgpu()
            .with_context_setup(setup)
            .build_ui_state(|ui, app: &mut ConvertApp| app.show_inset(ui), app)
    };
    let mut h = phone(ConvertApp::phone());
    h.run();
    save(&mut h, "8-phone-empty");
    let mut app = ConvertApp::phone();
    app.out_dir = common::temp("shots-phone").display().to_string();
    let mut long = paths.clone();
    long.retain(|p| p.extension().is_some_and(|e| e == "zip" || e == "epub"));
    app.add(long);
    let mut h = phone(app);
    h.run();
    save(&mut h, "9-phone-added");
    h.get_by_label("Public domain: free of copyright, anyone may use and share it").click();
    h.run();
    h.get_by_label("Convert 2 items").click();
    h.step();
    let start = std::time::Instant::now();
    while h.state().busy() && start.elapsed().as_secs() < 60 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    h.run_steps(30);
    save(&mut h, "10-phone-done");
}
