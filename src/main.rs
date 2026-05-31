// Use MiMalloc as the global allocator. egui allocates heavily every frame
// (tessellation, shape buffers); the default Windows system allocator is slow for
// that many-small-allocations pattern and tanks frame rate. MiMalloc fixes it.
// See egui discussions #5587 / #5199.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

// Reused unchanged modules
mod angles;
mod canvas;
mod csv_io;
mod data;
mod export;
mod model;
mod session;
mod ui_util;
mod undo;

// Phase-0 skeleton: new architecture modules
mod browser_core;
mod editor_core;
mod hud_anim;
mod hud_browser;
mod hud_canvas;
mod hud_editor;
mod hud_theme;
mod shell;
mod ui_classic;
mod ui_hud;

// src/app.rs and src/session_browser.rs are kept on disk as reference for
// later agents but are no longer compiled (mod declarations removed).

use clap::{Parser, ValueEnum};
use std::path::PathBuf;

/// Which UI skin to launch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)]
enum UiArg {
    #[default]
    Classic,
    Hud,
}

#[derive(Parser)]
#[command(name = "keypoint-editor")]
#[command(about = "Neck posture 3-keypoint annotation editor for AIAA pipeline")]
struct Cli {
    /// Session directory or root for --recursive
    path: Option<PathBuf>,

    /// Scan subdirectories for all sessions
    #[arg(long)]
    recursive: bool,

    /// UI skin: classic (default) or hud
    #[arg(long, value_enum, default_value_t = UiArg::Classic)]
    ui: UiArg,
}

fn main() -> eframe::Result<()> {
    // Windows: set console to UTF-8
    #[cfg(target_os = "windows")]
    {
        set_utf8_console();
    }

    let cli = Cli::parse();

    let mode = match cli.ui {
        UiArg::Classic => shell::UiMode::Classic,
        UiArg::Hud => shell::UiMode::Hud,
    };

    let (path, recursive) = if let Some(p) = cli.path {
        (p, cli.recursive)
    } else {
        // No args: file dialog, then recursive mode
        let picked = rfd::FileDialog::new()
            .set_title("Select inference_results directory")
            .pick_folder();

        match picked {
            Some(p) => (p, true),
            None => return Ok(()),
        }
    };

    if recursive {
        let sessions = data::find_sessions(&path);
        if sessions.is_empty() {
            eprintln!("No sessions found in {}", path.display());
            return Ok(());
        }
        shell::run_session_browser(sessions, path, mode)
    } else {
        if !csv_io::has_report_csv(&path) {
            eprintln!("No report CSV in {}", path.display());
            return Ok(());
        }
        shell::run_editor(path, mode)
    }
}

#[cfg(target_os = "windows")]
fn set_utf8_console() {
    unsafe extern "system" {
        fn SetConsoleOutputCP(code_page: u32) -> i32;
    }
    unsafe {
        SetConsoleOutputCP(65001);
    }
}
