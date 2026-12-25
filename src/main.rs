#![windows_subsystem = "windows"]
mod app;
mod devices;
mod dsp;
mod engine;
mod settings;
mod stream;
mod ui;
use windows::{Win32::UI::WindowsAndMessaging::*, core::*};

fn run() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("--engine") => engine::run(),
        Some("--stop") => {
            engine::stop();
            Ok(())
        }
        _ if engine::open_panel() => Ok(()),
        _ => app::run(),
    }
}
fn report(e: &Error) {
    let msg = format!("AutoGG 无法启动。\n{e:?}");
    let _ = std::fs::create_dir_all(devices::folder());
    let _ = std::fs::write(devices::folder().join("startup-error.txt"), &msg);
    unsafe {
        MessageBoxW(None, &HSTRING::from(&msg), w!("AutoGG"), MB_ICONERROR);
    }
}
fn main() {
    if let Err(e) = run() {
        report(&e)
    }
}
