#[path = "../src/devices.rs"]
mod devices;
use devices::*;
use windows::Win32::System::Com::*;
fn main() -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let command = std::env::args().nth(1).unwrap_or_default();
    if !command.is_empty() {
        match command.as_str() {
            "setup" => configure(false, false)?,
            "undo" if installed(false) => configure(false, true)?,
            _ => panic!("command not applicable"),
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    for d in list()? {
        println!(
            "{} {} {} {} | {} | {} | {}",
            if d.source() {
                "mic"
            } else if d.capture {
                "in "
            } else {
                "out"
            },
            if d.default { "*" } else { " " },
            if d.active { "on " } else { "off" },
            d.name,
            d.desc,
            d.adapter,
            d.slot
        );
    }
    Ok(())
}
