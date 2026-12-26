#![windows_subsystem = "windows"]

mod audio;
mod cleanup;
mod cli;
mod controller;
mod engine;
mod facts;
mod prompts;
mod history;
mod hotkey;
mod insert;
mod mistral;
mod models;
mod overlay;
mod settings;
mod sound;
mod ui;
mod worker;

use std::io::Write;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;

/// Appends to %APPDATA%\Whispreply\whispreply.log. Never contains dictated text or the API key.
pub fn log(msg: &str) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _g = LOCK.lock();
    let path = settings::config_dir().join("whispreply.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
        let _ = std::fs::rename(&path, path.with_extension("old.log"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {msg}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"));
    }
}

fn main() {
    std::panic::set_hook(Box::new(|p| log(&format!("panic: {p}"))));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a.starts_with("--") && a != "--hidden") {
        std::process::exit(cli::run(&args));
    }

    // Only one instance may own the hotkey; a second start brings up the window.
    let show = unsafe {
        let ev = CreateEventW(None, false, false, w!("Local\\WhispreplyShow")).expect("event");
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(ev);
            return;
        }
        ev
    };
    if let Err(e) = ui::run(args.iter().any(|a| a == "--hidden"), show) {
        log(&format!("window failed: {e}"));
        let text: Vec<u16> = format!("Whispreply konnte nicht starten:\n{e}").encode_utf16().chain([0]).collect();
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            MessageBoxW(None, windows::core::PCWSTR(text.as_ptr()), w!("Whispreply"), MB_ICONERROR);
        }
    }
}
