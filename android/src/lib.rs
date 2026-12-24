//! Sheaf Converter for Android: the library `MainActivity` (a
//! NativeActivity) loads. The window is the converter's own
//! (`sheaf_convert::app`); `sheaf_convert::android` holds what Android
//! needs besides.

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    use eframe::egui;
    sheaf_convert::android::init(app.clone());
    let options = eframe::NativeOptions {
        android_app: Some(app),
        renderer: eframe::Renderer::Glow,
        viewport: egui::ViewportBuilder::default().with_title("Sheaf Converter"),
        ..Default::default()
    };
    let r = eframe::run_native(
        "Sheaf Converter",
        options,
        Box::new(|cc| {
            sheaf_convert::app::setup(&cc.egui_ctx);
            Ok(Box::new(sheaf_convert::app::ConvertApp::for_android()))
        }),
    );
    if let Err(e) = r {
        sheaf_convert::android::log(&format!("the window couldn't open: {e}"));
    }
}
