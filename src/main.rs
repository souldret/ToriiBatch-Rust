// language: Rust, file: src/main.rs, target: Windows, Cargo
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod core;
mod ui;

use clap::Parser;
use crate::core::history::app_data_dir;
use crate::ui::app::ToriiBatchApp;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[cfg(windows)]
fn attach_parent_console_if_cli() {
    if std::env::args_os().len() > 1 {
        unsafe extern "system" {
            fn AttachConsole(dwProcessId: u32) -> i32;
        }
        const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_parent_console_if_cli() {}

fn init_logging() {
    let log_dir = app_data_dir().join("logs");
    let _ = std::fs::create_dir_all(&log_dir);
    let file_appender = tracing_appender::rolling::daily(&log_dir, "app.log");

    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("toriibatch_rust=info,warn"));

    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stdout))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(file_appender),
        )
        .try_init();
}

fn main() {
    attach_parent_console_if_cli();
    init_logging();
    core::updater::cleanup_old_update_artifacts();

    let parsed = cli::Cli::parse();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Tokio runtime baslatilamadi");

    // If a CLI subcommand was provided, execute headless CLI mode
    if let Some(cmd) = parsed.command {
        if let Err(e) = runtime.block_on(cli::run_cli(cmd)) {
            eprintln!("Hata: {e}");
            std::process::exit(1);
        }
        return;
    }

    // Default: Launch native desktop GUI
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("ToriiBatch — Rust Edition")
        .with_inner_size([1160.0, 740.0])
        .with_min_inner_size([880.0, 580.0])
        .with_drag_and_drop(true);
    if let Some(icon) = ui::icon::load_app_icon() {
        viewport = viewport.with_icon(icon);
    }

    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    let rt_handle = runtime.handle().clone();
    if let Err(e) = eframe::run_native(
        "ToriiBatch",
        native_options,
        Box::new(move |_cc| Ok(Box::new(ToriiBatchApp::new(rt_handle)))),
    ) {
        eprintln!("Uygulama penceresi acilamadi: {e}");
        std::process::exit(1);
    }
}
