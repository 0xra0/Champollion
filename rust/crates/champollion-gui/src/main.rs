//! Champollion GUI — entry point.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;

use eframe::egui;

fn main() -> eframe::Result {
    // `champollion-gui [files-or-dirs...]` preloads the given .pex files
    // (directories are scanned recursively) at startup.
    // `--screenshot <path>` (or `--screenshot=<path>`) stages a demo state:
    // loads the given files, selects and decompiles the first one, waits for
    // the UI to settle, saves a PNG of the window and exits. Useful for docs.
    let mut initial: Vec<std::path::PathBuf> = Vec::new();
    let mut screenshot: Option<std::path::PathBuf> = None;
    let mut args = std::env::args().skip(1).peekable();
    while let Some(a) = args.next() {
        if let Some(rest) = a.strip_prefix("--screenshot") {
            if let Some(p) = rest.strip_prefix('=') {
                screenshot = Some(std::path::PathBuf::from(p));
            } else if a == "--screenshot" {
                screenshot = args.next().map(std::path::PathBuf::from);
            }
        } else if !a.starts_with('-') {
            initial.push(std::path::PathBuf::from(a));
        }
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(load_icon()),
        ..Default::default()
    };

    eframe::run_native(
        "Champollion — Papyrus Decompiler",
        options,
        Box::new(|cc| {
            setup_style(&cc.egui_ctx);
            Ok(Box::new(app::ChampollionApp::new(cc, initial, screenshot)))
        }),
    )
}

/// Window icon (embedded, so the binary stays self-contained).
fn load_icon() -> egui::IconData {
    let rgba = generate_icon_rgba(64);
    egui::IconData {
        width: 64,
        height: 64,
        rgba,
    }
}

/// Simple "C" glyph on a rounded square, drawn procedurally.
fn generate_icon_rgba(size: usize) -> Vec<u8> {
    let mut rgba = vec![0u8; size * size * 4];
    let c = (size as f32 / 2.0, size as f32 / 2.0);
    let bg = [0.16, 0.34, 0.42];
    for y in 0..size {
        for x in 0..size {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = fx - c.0;
            let dy = fy - c.1;
            let r = (dx * dx + dy * dy).sqrt();
            let corner = (size as f32 * 0.5 - 6.0).max(0.0);
            let in_rounded = r < corner || (dx.abs() < corner && dy.abs() < corner)
                || (fx > corner && fx < size as f32 - corner && fy > 0.0 && fy < size as f32)
                || (fy > corner && fy < size as f32 - corner && fx > 0.0 && fx < size as f32);
            let idx = (y * size + x) * 4;
            if in_rounded && r < size as f32 * 0.5 {
                // Ring: draw a "C" — gap on the right side.
                let angle = dy.atan2(dx);
                let gap = angle.abs() < 0.55 && dx > 0.0;
                if r > size as f32 * 0.5 - 9.0 || (r > size as f32 * 0.22 && r < size as f32 * 0.36 && !gap) {
                    rgba[idx] = (bg[0] * 255.0) as u8;
                    rgba[idx + 1] = (bg[1] * 255.0) as u8;
                    rgba[idx + 2] = (bg[2] * 255.0) as u8;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    rgba
}

/// Modern dark theme: rounded panels, calm accent, comfortable spacing.
fn setup_style(ctx: &egui::Context) {
    use egui::{Color32, Visuals};
    let mut visuals = Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(24, 26, 32);
    visuals.window_fill = Color32::from_rgb(28, 30, 37);
    visuals.extreme_bg_color = Color32::from_rgb(17, 18, 23);
    visuals.faint_bg_color = Color32::from_rgb(31, 34, 42);
    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(31, 34, 42);
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(200, 205, 215));
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(38, 42, 52);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(46, 51, 63);
    visuals.widgets.active.bg_fill = Color32::from_rgb(52, 58, 72);
    visuals.widgets.active.bg_fill = Color32::from_rgb(38, 92, 110);
    visuals.selection.bg_fill = Color32::from_rgb(38, 132, 156);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, Color32::from_rgb(225, 245, 255));
    visuals.override_text_color = Some(Color32::from_rgb(214, 219, 229));
    
    
    ctx.set_visuals(visuals.clone());

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.visuals = visuals.clone();
    ctx.set_style(style);
}
