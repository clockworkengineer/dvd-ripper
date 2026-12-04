#![windows_subsystem = "windows"]

/*!
 * @file main.rs
 * @brief DVD Ripper binary entry point supporting both GUI and CLI modes for Movies & TV Series.
 */

use anyhow::Result;
use clap::Parser;
use std::sync::Arc;

use dvd_ripper::application::cli_runner::CliApplicationRunner;
use dvd_ripper::cli::Args;
use dvd_ripper::daemon::run_daemon_with_container;
#[cfg(feature = "gui")]
use dvd_ripper::gui;
use dvd_ripper::{AppContainer, AppInitializer};

/// Main entry point executing GUI application or CLI transcoding process.
fn main() -> Result<()> {
    #[cfg(feature = "gui")]
    {
        // Launch native desktop GUI when invoked with no command-line arguments;
        // passing any flag or positional argument routes directly into CLI mode.
        let is_cli = std::env::args_os().len() > 1;

        if !is_cli {
            if let Err(e) = gui::run_gui() {
                eprintln!("GUI Error: {}", e);
            }
            return Ok(());
        }
    }

    // Attach to parent console if running from terminal in CLI mode on Windows
    #[cfg(target_os = "windows")]
    // SAFETY: `AttachConsole(ATTACH_PARENT_PROCESS = 0xFFFFFFFF)` is a standard Win32 FFI call
    // with no pointer arguments; failure is safely ignored when launched without a parent console.
    unsafe {
        unsafe extern "system" {
            fn AttachConsole(dwProcessId: u32) -> i32;
        }
        AttachConsole(0xFFFFFFFF);
    }

    // CLI mode execution path
    let mut args = Args::parse();
    let app_initializer = AppInitializer;
    let _cfg = app_initializer.bootstrap(&mut args);
    let container = Arc::new(AppContainer::build_from_args(&args));

    if args.daemon {
        return run_daemon_with_container(args, 10, container);
    }

    let runner = CliApplicationRunner::new(container);
    runner.run(args)
}
