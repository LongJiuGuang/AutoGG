//! Optional local smoke test. The physical input is briefly opened with the
//! final DSP output muted. No input data is read by the test or saved.
#![allow(dead_code)]
#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/dsp.rs"]
mod dsp;
#[path = "../src/engine.rs"]
mod engine;
#[path = "../src/settings.rs"]
mod settings;
#[path = "../src/stream.rs"]
mod stream;
use std::{
    fs,
    os::windows::io::AsRawHandle,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::*,
    System::{Com::*, ProcessStatus::*, Threading::*},
};

struct Backend(Child);
impl Drop for Backend {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            engine::stop();
            for _ in 0..30 {
                if self.0.try_wait().ok().flatten().is_some() {
                    return;
                }
                thread::sleep(Duration::from_millis(100));
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
fn cpu_time(process: HANDLE) -> f64 {
    let mut times = [FILETIME::default(); 4];
    let [start, end, kernel, user] = &mut times;
    unsafe {
        GetProcessTimes(process, start, end, kernel, user).unwrap();
    }
    let ticks = |x: FILETIME| ((x.dwHighDateTime as u64) << 32) + x.dwLowDateTime as u64;
    (ticks(*kernel) + ticks(*user)) as f64 * 1e-7
}
fn cycles(process: HANDLE) -> u64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryProcessCycleTime(process: HANDLE, cycles: *mut u64) -> windows::core::BOOL;
    }
    let mut count = 0;
    unsafe { QueryProcessCycleTime(process, &mut count).ok().unwrap() };
    count
}

#[test]
#[ignore = "temporarily opens the default physical microphone, muted, for a CPU and memory test"]
fn muted_background() {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
    assert_eq!(engine::status().0, 0, "an existing engine is running");
    let devices = devices::list().unwrap();
    let source = devices.iter().find(|d| d.default && d.source()).unwrap();
    let cable = [false, true]
        .into_iter()
        .find(|c| {
            devices::pair(&devices, *c)
                .is_some_and(|(o, m)| o.active && m.active && m.desc == devices::NAME)
        })
        .unwrap();
    let root = std::env::temp_dir().join(format!("AutoGG-test-{}", std::process::id()));
    let dir = root.join("AutoGG");
    fs::create_dir(&root).unwrap();
    fs::create_dir(&dir).unwrap();
    let path = dir.join("settings.txt");
    let settings = format!(
        "{}\n{cable}\n-10 -6 -2 -2 -1 1 2 3 1 -1 -3 0 1\n",
        source.id
    );
    fs::write(&path, &settings).unwrap();
    let mut child = Backend(
        Command::new(env!("CARGO_BIN_EXE_AutoGG"))
            .arg("--engine")
            .env("LOCALAPPDATA", &root)
            .spawn()
            .unwrap(),
    );
    for _ in 0..80 {
        if engine::status().0 == engine::RUNNING {
            break;
        }
        assert!(child.0.try_wait().unwrap().is_none());
        thread::sleep(Duration::from_millis(100));
    }
    eprintln!(
        "state {:?} error {:?}",
        engine::status(),
        fs::read_to_string(dir.join("audio-error.txt")).ok()
    );
    assert_eq!(engine::status(), (engine::RUNNING, 0.));
    let handle = HANDLE(child.0.as_raw_handle());
    let seconds = 45;
    let t0 = Instant::now();
    let cpu0 = cpu_time(handle);
    let cycles0 = cycles(handle);
    thread::sleep(Duration::from_secs(seconds / 2));
    fs::write(&path, settings.replace("-10 -6", "-8 -5")).unwrap();
    engine::notify();
    thread::sleep(Duration::from_secs(seconds - seconds / 2));
    let elapsed = t0.elapsed().as_secs_f64();
    let cpu = (cpu_time(handle) - cpu0) / elapsed * 100.;
    let cps = (cycles(handle) - cycles0) as f64 / elapsed;
    let mut mem = PROCESS_MEMORY_COUNTERS::default();
    mem.cb = std::mem::size_of_val(&mem) as u32;
    unsafe {
        K32GetProcessMemoryInfo(handle, &mut mem, mem.cb)
            .ok()
            .unwrap()
    };
    let logical = thread::available_parallelism().unwrap().get();
    eprintln!(
        "{seconds}s 10 filters active, muted. {cpu:.3}% of one logical processor, {:.4}% of {logical} logical processors, {cps:.0} cycles/s, {:.2} MiB working set",
        cpu / logical as f64,
        mem.WorkingSetSize as f64 / 1048576.
    );
    assert!(cps > 0.);
    assert_eq!(engine::status(), (engine::RUNNING, 0.));
    engine::stop();
    for _ in 0..30 {
        if child.0.try_wait().unwrap().is_some() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(child.0.try_wait().unwrap().is_some_and(|s| s.success()));
    assert_eq!(engine::status().0, 0);
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
    fs::remove_dir(root).unwrap();
    unsafe { CoUninitialize() };
}
