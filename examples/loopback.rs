//! Send a low-level sine into the paired virtual device only. No physical mic.
#![allow(dead_code)]
#[path = "../src/devices.rs"]
mod devices;
#[path = "../src/dsp.rs"]
mod dsp;
#[path = "../src/stream.rs"]
mod stream;
use std::{
    f32::consts::TAU,
    time::{Duration, Instant},
};
use stream::*;
use windows::Win32::System::{Com::*, Threading::*};
fn main() -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let all = devices::list()?;
    let (out, mic) =
        devices::pair(&all, std::env::args().any(|s| s == "--cable")).expect("no pair");
    assert!(mic.name.starts_with(devices::NAME) && out.active && mic.active);
    let input = Stream::open(mic)?;
    let output = Stream::open(out)?;
    println!(
        "capture {}ch {} frames, render {}ch {} frames",
        input.channels, input.capacity, output.channels, output.capacity
    );
    let (mut phase, mut samples, mut power, mut s, mut c) = (0u32, 0u32, 0f64, 0f64, 0f64);
    let mut params = dsp::FLAT;
    if std::env::args().any(|s| s == "--eq") {
        params[5] = 6;
    }
    let mut eq = dsp::Equalizer::new(&params);
    input.start()?;
    output.start()?;
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1400) {
        let wait = unsafe { WaitForMultipleObjects(&[input.event.0, output.event.0], false, 1000) };
        match wait.0 {
            0 => input.drain(|x| {
                if t.elapsed().as_millis() > 200 {
                    let a = (samples % 48) as f64 * std::f64::consts::TAU / 48.;
                    samples += 1;
                    power += (x * x) as f64;
                    s += x as f64 * a.sin();
                    c += x as f64 * a.cos();
                }
            })?,
            1 => output.fill(|| {
                phase = (phase + 1) % 48;
                eq.process(0.05 * (phase as f32 * TAU / 48.).sin())
            })?,
            _ => panic!("no audio events"),
        }
    }
    let amp = 2. * s.hypot(c) / samples as f64;
    println!(
        "samples={samples} rms={:.6} 1kHz={amp:.6}",
        (power / samples as f64).sqrt()
    );
    let db = 20. * (amp / 0.05).log10();
    println!("measured gain {db:.3} dB");
    assert!(
        samples > 40000 && (db - params[5] as f64).abs() < 0.5,
        "unexpected gain"
    );
    Ok(())
}
