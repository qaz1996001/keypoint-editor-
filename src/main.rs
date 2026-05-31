// Use MiMalloc as the global allocator. egui allocates heavily every frame
// (tessellation, shape buffers); the default Windows system allocator is slow for
// that many-small-allocations pattern and tanks frame rate. MiMalloc fixes it.
// See egui discussions #5587 / #5199.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

mod angles;
mod app;
mod canvas;
mod csv_io;
mod data;
mod export;
mod model;
mod session;
mod session_browser;
mod ui_util;
mod undo;

use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "keypoint-editor")]
#[command(about = "Neck posture 3-keypoint annotation editor for AIAA pipeline")]
struct Cli {
    /// Session directory or root for --recursive
    path: Option<PathBuf>,

    /// Scan subdirectories for all sessions
    #[arg(long)]
    recursive: bool,
}

fn main() -> eframe::Result<()> {
    // Windows: set console to UTF-8
    #[cfg(target_os = "windows")]
    {
        set_utf8_console();
    }

    let cli = Cli::parse();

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
        session_browser::run_session_browser(sessions, path)
    } else {
        if !csv_io::has_report_csv(&path) {
            eprintln!("No report CSV in {}", path.display());
            return Ok(());
        }
        app::run_editor(path)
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
