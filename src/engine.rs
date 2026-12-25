//! A standalone Win32 tray process. No XAML runtime or polling when idle.
use crate::{devices, dsp::*, settings::Settings, stream::Stream};
use std::{
    process::Command,
    sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering::*},
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::*,
        System::{Com::*, LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::*,
};

const CLASS: PCWSTR = w!("AutoGG.Audio.1");
const TRAY: u32 = WM_APP + 1;
const RELOAD: u32 = WM_APP + 2;
const QUERY: u32 = WM_APP + 3;
pub const TITLE: PCWSTR = w!("AutoGG · 麦克风均衡器");
pub const STARTING: u32 = 1;
pub const RUNNING: u32 = 2;
pub const NO_INPUT: u32 = 3;
pub const NO_OUTPUT: u32 = 4;
pub const ERROR: u32 = 5;
const QUIT: u32 = WM_APP + 4;
static RECREATE: AtomicU32 = AtomicU32::new(0);
static STATE: AtomicU32 = AtomicU32::new(STARTING);
static PEAK: AtomicU32 = AtomicU32::new(0);
static STOP: AtomicBool = AtomicBool::new(false);
static DIRTY: AtomicBool = AtomicBool::new(false);
static PARAMS: [AtomicI32; 13] = [const { AtomicI32::new(0) }; 13];

fn reload() {
    if let Some(s) = Settings::read() {
        for (p, n) in PARAMS.iter().zip(s.params) {
            p.store(n, Relaxed)
        }
        DIRTY.store(true, Release);
    }
}
fn params() -> Params {
    std::array::from_fn(|i| PARAMS[i].load(Relaxed))
}

fn route(cfg: &Settings) -> Result<()> {
    let all = devices::list()?;
    let Some(src) = all.iter().find(|d| d.source() && d.id == cfg.input) else {
        STATE.store(NO_INPUT, Relaxed);
        return Ok(());
    };
    let Some((out, _)) = devices::pair(&all, cfg.cable)
        .filter(|(o, m)| o.active && m.active && m.desc == devices::NAME)
    else {
        STATE.store(NO_OUTPUT, Relaxed);
        return Ok(());
    };
    let output = Stream::open(out)?;
    let input = Stream::open(src)?;
    let events = [input.event.0, output.event.0];
    let mut queue = Queue::new((input.capacity.max(output.capacity) / 2) as usize);
    let mut eq = Equalizer::new(&params());
    input.start()?;
    output.start()?;
    let mut last = [Instant::now(); 2];
    while !STOP.load(Relaxed) {
        let event = unsafe { WaitForMultipleObjects(&events, false, 400) }.0 as usize;
        if event > 1 || last[1 - event].elapsed() > Duration::from_secs(1) {
            return Err(Error::from_hresult(E_FAIL));
        }
        last[event] = Instant::now();
        if DIRTY.swap(false, Acquire) {
            eq.set(&params());
        }
        if event == 0 {
            input.drain(|x| queue.push(eq.process(x)))?;
        } else {
            let mut peak = 0f32;
            queue.prepare();
            output.fill(|| {
                let x = queue.pop();
                peak = peak.max(x.abs());
                x
            })?;
            PEAK.fetch_max((peak * 65535.) as u32, Relaxed);
            STATE.store(RUNNING, Relaxed);
        }
    }
    Ok(())
}

fn worker(cfg: Settings) {
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        STATE.store(ERROR, Relaxed);
        return;
    }
    while !STOP.load(Relaxed) {
        if let Err(err) = route(&cfg) {
            if STATE.swap(ERROR, Relaxed) != ERROR {
                let _ = std::fs::write(
                    devices::folder().join("audio-error.txt"),
                    format!("{err:?}"),
                );
            }
        }
        if !STOP.load(Relaxed) {
            thread::park_timeout(Duration::from_secs(3))
        }
    }
    unsafe { CoUninitialize() };
}

fn find() -> Option<HWND> {
    unsafe { FindWindowW(CLASS, None).ok() }
}
pub fn open_panel() -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(None, TITLE) {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
            return true;
        }
    }
    false
}
pub fn status() -> (u32, f32) {
    let Some(hwnd) = find() else { return (0, 0.) };
    let mut value = 0;
    unsafe {
        let _ = SendMessageTimeoutW(
            hwnd,
            QUERY,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            40,
            Some(&mut value),
        );
    }
    if value == 0 {
        return (STARTING, 0.);
    }
    ((value >> 16) as u32, (value & 65535) as f32 / 65535.)
}
pub fn notify() {
    if let Some(hwnd) = find() {
        unsafe {
            let _ = PostMessageW(Some(hwnd), RELOAD, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn stop() {
    if let Some(hwnd) = find() {
        unsafe {
            let _ = PostMessageW(Some(hwnd), QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
pub fn start() -> std::io::Result<()> {
    if find().is_none() {
        Command::new(std::env::current_exe()?)
            .arg("--engine")
            .spawn()?;
    }
    Ok(())
}

pub fn icon() -> HICON {
    unsafe {
        LoadIconW(
            GetModuleHandleW(None).ok().map(Into::into),
            PCWSTR(101 as *const u16),
        )
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default()
    }
}
fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        hIcon: icon(),
        uCallbackMessage: TRAY,
        ..Default::default()
    };
    for (c, v) in data
        .szTip
        .iter_mut()
        .zip("AutoGG · 麦克风均衡器　双击打开".encode_utf16())
    {
        *c = v
    }
    unsafe { Shell_NotifyIconW(action, &data).as_bool() }
}
fn show_panel() {
    if !open_panel()
        && let Ok(exe) = std::env::current_exe()
    {
        let _ = Command::new(exe).spawn();
    }
}
fn menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("打开 AutoGG"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("停止处理并退出后台"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        )
        .0;
        let _ = DestroyMenu(menu);
        match choice {
            1 => show_panel(),
            2 => PostQuitMessage(0),
            _ => {}
        }
    }
}
unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            TRAY => match l.0 as u32 {
                WM_LBUTTONDBLCLK => show_panel(),
                WM_RBUTTONUP => menu(hwnd),
                _ => (),
            },
            RELOAD => reload(),
            QUERY => {
                return LRESULT(((STATE.load(Relaxed) << 16) | PEAK.swap(0, Relaxed)) as isize);
            }
            QUIT | WM_CLOSE | WM_DESTROY => PostQuitMessage(0),
            _ if msg > 0 && msg == RECREATE.load(Relaxed) => {
                tray(hwnd, NIM_ADD);
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
        LRESULT(0)
    }
}

pub fn run() -> Result<()> {
    unsafe {
        let _lock = CreateMutexW(None, false, w!("Local\\AutoGG.Audio.1"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS || find().is_some() {
            return Ok(());
        }
        let Some(cfg) = Settings::read() else {
            return Err(Error::new(E_FAIL, "请先在 AutoGG 中选择麦克风"));
        };
        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(Error::from_thread());
        }
        RECREATE.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            CLASS,
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        if !tray(hwnd, NIM_ADD) {
            return Err(Error::new(E_FAIL, "无法建立系统托盘图标"));
        }
        reload();
        let task = thread::spawn(move || worker(cfg));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        STOP.store(true, Relaxed);
        task.thread().unpark();
        let _ = task.join();
        tray(hwnd, NIM_DELETE);
        let _ = DestroyWindow(hwnd);
        let _ = CloseHandle(_lock);
        Ok(())
    }
}
