// no console window behind the converter on Windows
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::Ordering;

use eframe::egui;
use sheaf_convert::app::{ConvertApp, FRAMES, setup};

/// The ways to the GPU already tried, by restarts of this program.
const TRIED: &str = "SHEAF_CONVERT_TRIED";

fn main() -> ExitCode {
    // files given on the command line, or by "Open with"
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.iter().any(|a| a == "--version") {
        println!("sheaf-convert {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let error = match std::panic::catch_unwind(|| window(args.clone())) {
        Ok(Ok(())) => return ExitCode::SUCCESS,
        Ok(Err(e)) => e.to_string(),
        Err(p) => p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into()),
    };
    if FRAMES.load(Ordering::Relaxed) >= 3 {
        // it was working: a bug, not the graphics driver
        return ExitCode::FAILURE;
    }
    // The graphics driver couldn't draw this way (e.g. no Vulkan, or a
    // shader compiler without a feature). A window can be opened only once
    // per process, so start again with the next way.
    let current = std::env::var("WGPU_BACKEND").unwrap_or_else(|_| "default".into());
    let mut tried: Vec<String> = std::env::var(TRIED).unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(str::to_string).collect();
    tried.push(current.to_lowercase());
    let order: &[&str] = if cfg!(windows) { &["dx12", "vulkan", "gl"] } else { &["vulkan", "gl"] };
    if let Some(next) = order.iter().find(|b| !tried.iter().any(|t| t == *b))
        && let Ok(exe) = std::env::current_exe()
    {
        eprintln!("sheaf-convert: drawing with {current} failed ({error}); trying {next}");
        if let Ok(status) = std::process::Command::new(exe).args(&args).env("WGPU_BACKEND", next).env(TRIED, tried.join(",")).status() {
            return if status.success() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
        }
    }
    if std::env::var_os(TRIED).is_none() || tried.len() >= order.len() {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Sheaf Converter")
            .set_description(format!("Sheaf Converter couldn't open its window: the graphics driver refused every way it tried ({}).\n\n{error}", tried.join(", ")))
            .show();
    }
    ExitCode::FAILURE
}

fn window(args: Vec<PathBuf>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Sheaf Converter")
            .with_app_id("org.sheafpack.Convert")
            .with_inner_size([900.0, 720.0])
            .with_min_inner_size([560.0, 420.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };
    eframe::run_native(
        "Sheaf Converter",
        options,
        Box::new(move |cc| {
            setup(&cc.egui_ctx);
            let mut app = ConvertApp::new();
            app.add(args);
            Ok(Box::new(app))
        }),
    )
}
