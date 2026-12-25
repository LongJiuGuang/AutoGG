use crate::{
    devices::{self, Device},
    dsp::*,
    engine,
    settings::Settings,
};
use naui_winui3::{
    IWindowNative,
    Microsoft::UI::{
        Dispatching::*,
        Xaml::{
            Controls::Primitives::RangeBaseValueChangedEventHandler, Controls::*,
            Markup::XamlReader, Media::*, *,
        },
    },
};
use std::{cell::RefCell, fmt::Write, time::Instant};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::*,
};

const FREQ: [&str; 10] = [
    "31", "63", "125", "250", "500", "1k", "2k", "4k", "8k", "16k",
];
fn layout() -> Result<FrameworkElement> {
    let mut bands = String::new();
    for (i, label) in FREQ.iter().enumerate() {
        let _ = write!(
            bands,
            r#"<StackPanel Grid.Column="{}" HorizontalAlignment="Center" Spacing="3">
            <TextBlock x:Name="V{i}" FontSize="14" FontWeight="SemiBold" HorizontalAlignment="Center"/>
            <Slider x:Name="S{i}" Minimum="-12" Maximum="12" StepFrequency="1" TickFrequency="3" Orientation="Vertical" Height="148" HorizontalAlignment="Center" AutomationProperties.Name="{label} Hz"/>
            <TextBlock Text="{label} Hz" FontSize="12" HorizontalAlignment="Center" Foreground="{{ThemeResource TextFillColorSecondaryBrush}}"/>
            </StackPanel>"#,
            i + 1
        );
    }
    let xaml = include_str!("panel.xaml")
        .replace("$COLS", &"<ColumnDefinition Width=\"*\"/>".repeat(10))
        .replace("$BANDS", &bands);
    XamlReader::Load(&HSTRING::from(xaml))?.cast()
}

fn graph(p: &Params) -> Result<UIElement> {
    let db = curve(p);
    let mut lines = String::new();
    let mut dots = String::new();
    let mut path = String::new();
    for (i, value) in db.iter().enumerate() {
        let x = 40. + i as f64 * 4.;
        let y = 52. - value.clamp(-12., 12.) * 3.8;
        let _ = write!(path, "{} {x:.1},{y:.2} ", if i == 0 { "M" } else { "L" });
        if i % 20 == 0 {
            let _ = write!(lines, "M{x},4 L{x},100 ");
            let _ = write!(
                dots,
                r#"<Ellipse Canvas.Left="{}" Canvas.Top="{}" Width="7" Height="7" Fill="{{ThemeResource AccentFillColorDefaultBrush}}" Stroke="{{ThemeResource LayerFillColorDefaultBrush}}" StrokeThickness="1"/>"#,
                x - 3.5,
                y - 3.5
            );
        }
    }
    let xml = format!(
        r#"<Viewbox xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" Stretch="Fill">
        <Canvas Width="800" Height="104">
          <Path Data="M0,6 L800,6 M0,29 L800,29 M0,75 L800,75 M0,98 L800,98 {lines}" Stroke="{{ThemeResource DividerStrokeColorDefaultBrush}}" StrokeThickness="0.7"/>
          <Path Data="M0,52 L800,52" Stroke="{{ThemeResource TextFillColorTertiaryBrush}}" StrokeDashArray="4,4" Opacity="0.6"/>
          <Path Data="{path} L760,104 L40,104 Z" Fill="{{ThemeResource AccentFillColorDefaultBrush}}" Opacity="0.09"/>
          <Path Data="{path}" Stroke="{{ThemeResource AccentFillColorDefaultBrush}}" StrokeThickness="2.3" StrokeLineJoin="Round"/>{dots}
        </Canvas></Viewbox>"#
    );
    XamlReader::Load(&HSTRING::from(xml))?.cast()
}

fn position(window: &Window) -> Result<HWND> {
    unsafe {
        let hwnd = window.cast::<IWindowNative>()?.WindowHandle()?;
        let scale = GetDpiForWindow(hwnd) as f64 / 96.;
        let mut monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(
            MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        )
        .as_bool()
        {
            let r = monitor.rcWork;
            let w = ((942. * scale) as i32).min(r.right - r.left - 16);
            let h = ((790. * scale) as i32).min(r.bottom - r.top - 12);
            SetWindowPos(
                hwnd,
                None,
                (r.left + r.right - w) / 2,
                (r.top + r.bottom - h) / 2,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
        }
        for size in [0, 1] {
            SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(size)),
                Some(LPARAM(engine::icon().0 as isize)),
            );
        }
        Ok(hwnd)
    }
}

struct Panel {
    _window: Window,
    root: FrameworkElement,
    hwnd: HWND,
    timer: DispatcherQueueTimer,
    settings: Settings,
    devices: Vec<Device>,
    ready: bool,
    state: u32,
    peak: f32,
    meter: ProgressBar,
    level: TextBlock,
    starting: Option<Instant>,
    scroll: bool,
}
thread_local! {static UI:RefCell<Option<Panel>>=const{RefCell::new(None)};}

// Programmatic changes also fire WinUI events synchronously. Ignore those while
// updating the panel, and keep all WinRT control references on the UI thread.
fn dispatch(f: impl FnOnce(&mut Panel) -> Result<()>) -> Result<()> {
    UI.with(|slot| {
        if let Ok(mut s) = slot.try_borrow_mut()
            && let Some(p) = s.as_mut()
            && let Err(e) = f(p)
        {
            let _ = p.text("Hint", &format!("{}  ({:08X})", e.message(), e.code().0));
        }
    });
    Ok(())
}
fn append(c: &ComboBox, text: &str) -> Result<()> {
    let item = ComboBoxItem::new()?;
    let title = TextBlock::new()?;
    title.SetText(&HSTRING::from(text))?;
    item.SetContent(&title)?;
    c.Items()?.Append(&item)
}
fn selected(c: &ComboBox, n: i32) -> Result<()> {
    if c.SelectedIndex()? != n {
        c.SetSelectedIndex(n)?
    }
    Ok(())
}
impl Panel {
    fn get<T: Interface>(&self, id: &str) -> Result<T> {
        self.root.FindName(&HSTRING::from(id))?.cast()
    }
    fn text(&self, id: &str, value: &str) -> Result<()> {
        self.get::<TextBlock>(id)?.SetText(&HSTRING::from(value))
    }
    fn enable(&self, id: &str, enabled: bool) -> Result<()> {
        self.get::<Control>(id)?.SetIsEnabled(enabled)
    }
    fn save(&self) -> Result<()> {
        if cfg!(test) {
            return Ok(());
        }
        self.settings
            .save()
            .map_err(|e| Error::new(E_FAIL, format!("设置保存失败，{e}")))?;
        engine::notify();
        Ok(())
    }
    fn refresh(&mut self) -> Result<()> {
        self.devices = devices::list()?;
        let combo = self.get::<ComboBox>("Input")?;
        combo.Items()?.Clear()?;
        let mut index = -1;
        for (i, d) in self.devices.iter().filter(|d| d.source()).enumerate() {
            append(&combo, &d.name)?;
            if self.settings.input == d.id || (self.settings.input.is_empty() && i == 0) {
                index = i as i32;
                self.settings.input = d.id.clone();
            }
        }
        selected(&combo, index)?;
        let driver = self.get::<ComboBox>("Driver")?;
        if !devices::installed(self.settings.cable)
            && devices::pair(&self.devices, self.settings.cable).is_none()
            && devices::pair(&self.devices, !self.settings.cable).is_some()
        {
            self.settings.cable = !self.settings.cable;
        }
        selected(&driver, self.settings.cable as i32)?;
        self.route_view()
    }
    fn route_view(&mut self) -> Result<()> {
        let busy = self.state != 0;
        let pair = devices::pair(&self.devices, self.settings.cable);
        self.ready = pair.is_some_and(|(o, m)| o.active && m.active && m.desc == devices::NAME);
        let source = self
            .devices
            .iter()
            .any(|d| d.source() && d.id == self.settings.input);
        let out = match pair {
            Some((_, m)) if self.ready => m.name.as_str(),
            Some(_) => "请在设备设置中启用 AutoGG",
            None => "未找到虚拟音频通道",
        };
        self.text("Output", out)?;
        self.enable("Power", busy || self.ready && source)?;
        for id in ["Input", "Driver", "Refresh"] {
            self.enable(id, !busy)?;
        }
        self.enable("Setup", !busy && pair.is_some() && !self.ready)?;
        self.enable("Undo", !busy && devices::installed(self.settings.cable))?;
        self.text(
            "Hint",
            match self.state {
                engine::NO_INPUT => "麦克风已断开，正在重试。停止后可重新选择输入。",
                engine::NO_OUTPUT => "虚拟通道已断开，请检查设备设置。",
                engine::ERROR => "无法打开音频流，正在重试。请检查麦克风权限和独占模式。",
                _ if pair.is_none() => {
                    "请在设备设置中选择已安装的 SteelSeries Sonar 或 VB-CABLE 通道。"
                }
                _ if !self.ready => "请打开设备设置，启用 AutoGG 虚拟麦克风。",
                _ if !source => "请选择可用的实体麦克风。",
                _ if busy => {
                    "在通话或录音软件中选择 AutoGG。关闭窗口后，音频处理将继续在托盘运行。"
                }
                _ => "开始处理后，在系统或通话软件的麦克风列表中选择 AutoGG。",
            },
        )
    }
    fn update_state(&mut self, s: u32) -> Result<()> {
        self.state = s;
        self.route_view()?;
        let busy = s != 0;
        let mute = self.settings.params[MUTE] != 0;
        self.text("PowerText", if busy { "停止处理" } else { "开始处理" })?;
        self.get::<FontIcon>("PowerGlyph")?
            .SetGlyph(&HSTRING::from(if busy { "\u{E71A}" } else { "\u{E768}" }))?;
        self.get::<FontIcon>("MuteGlyph")?
            .SetGlyph(&HSTRING::from(if mute { "\u{EC54}" } else { "\u{E720}" }))?;
        self.text("MuteText", if mute { "取消静音" } else { "静音" })?;
        let (msg, (r, g, b)) = match s {
            0 => ("未启动", (139, 145, 154)),
            engine::STARTING => ("正在连接", (19, 145, 201)),
            engine::RUNNING if mute => ("已静音", (215, 149, 45)),
            engine::RUNNING => ("正在处理", (11, 171, 128)),
            _ => ("连接异常", (223, 92, 64)),
        };
        self.get::<Border>("Dot")?
            .SetBackground(&SolidColorBrush::CreateInstanceWithColor(
                windows::UI::Color {
                    A: 255,
                    R: r,
                    G: g,
                    B: b,
                },
            )?)?;
        self.text("State", msg)
    }
    fn sync_eq(&self) -> Result<()> {
        let p = &self.settings.params;
        let enable = p[BYPASS] == 0;
        self.get::<ToggleSwitch>("Eq")?.SetIsOn(enable)?;
        for (i, v) in p[..=PRE].iter().enumerate() {
            let slider = self.get::<Slider>(&format!("S{i}"))?;
            if slider.Value()? != *v as f64 {
                slider.SetValue2(*v as f64)?;
            }
            let mut label = if *v > 0 {
                format!("+{v}")
            } else {
                v.to_string()
            };
            if i == PRE {
                label.push_str(" dB")
            }
            self.text(&format!("V{i}"), &label)?;
        }
        let pick = PRESETS
            .iter()
            .position(|(_, v)| v[..] == p[..=PRE])
            .unwrap_or(PRESETS.len());
        let combo = self.get::<ComboBox>("Preset")?;
        if self.settings.custom.is_some() && combo.Items()?.Size()? == PRESETS.len() as u32 {
            append(&combo, "自定义")?;
        }
        selected(&combo, pick as i32)?;
        self.get::<FrameworkElement>("Bands")?
            .SetOpacity(if enable { 1. } else { 0.53 })?;
        self.get::<Border>("Chart")?.SetChild(&graph(p)?)
    }
    fn change_eq(&mut self, index: usize) -> Result<()> {
        self.settings.params[index] =
            self.get::<Slider>(&format!("S{index}"))?.Value()?.round() as i32;
        let bands = &self.settings.params[..=PRE];
        if !PRESETS.iter().any(|(_, values)| values[..] == *bands) {
            self.settings.custom = bands.try_into().ok();
        }
        self.sync_eq()?;
        self.save()
    }
    fn preset(&mut self, i: usize) -> Result<()> {
        if let Some((_, values)) = PRESETS.get(i) {
            self.settings.params[..=PRE].copy_from_slice(values);
        } else if let Some(values) = self.settings.custom {
            self.settings.params[..=PRE].copy_from_slice(&values);
        }
        self.sync_eq()?;
        self.save()
    }
    fn select(&mut self, id: &str) -> Result<()> {
        let index = self.get::<ComboBox>(id)?.SelectedIndex()?;
        if index < 0 {
            return Ok(());
        }
        match id {
            "Preset" => return self.preset(index as usize),
            "Input" => {
                if let Some(d) = self
                    .devices
                    .iter()
                    .filter(|d| d.source())
                    .nth(index as usize)
                {
                    self.settings.input = d.id.clone();
                }
            }
            "Driver" => self.settings.cable = index == 1,
            _ => {}
        }
        self.route_view()?;
        self.save()
    }
    fn click(&mut self, id: &str) -> Result<()> {
        match id {
            "Power" => {
                if self.state == 0 {
                    self.save()?;
                    engine::start().map_err(|e| Error::new(E_FAIL, e.to_string()))?;
                    self.starting = Some(Instant::now());
                    self.update_state(engine::STARTING)?;
                    self.enable("Power", false)?;
                } else {
                    engine::stop();
                    self.enable("Power", false)?;
                }
            }
            "Reset" => self.preset(0)?,
            "Mute" => {
                self.settings.params[MUTE] ^= 1;
                if let Err(err) = self.save() {
                    self.settings.params[MUTE] ^= 1;
                    return Err(err);
                }
                self.update_state(self.state)?;
            }
            "Refresh" => self.refresh()?,
            "Manage" => {
                let b = self.get::<Border>("Advanced")?;
                let open = b.Visibility()? == Visibility::Collapsed;
                b.SetVisibility(if open {
                    Visibility::Visible
                } else {
                    Visibility::Collapsed
                })?;
                self.scroll = open;
            }
            "Setup" | "Undo" => {
                if self.state != 0 {
                    return Ok(());
                }
                let r = devices::configure(self.settings.cable, id == "Undo");
                self.refresh()?;
                r?;
                self.save()?;
            }
            "Sound" => {
                let _ = std::process::Command::new("control.exe")
                    .arg("mmsys.cpl,,1")
                    .spawn();
            }
            _ => {}
        }
        Ok(())
    }
    fn tick(&mut self) -> Result<()> {
        let minimized = unsafe { IsIconic(self.hwnd).as_bool() };
        let next = if minimized || self.state == 0 {
            5_000_000
        } else {
            660_000
        };
        if self.timer.Interval()?.Duration != next {
            self.timer.SetInterval(TimeSpan { Duration: next })?;
        }
        if minimized {
            return Ok(());
        }
        if self.scroll {
            let sc = self.root.cast::<ScrollViewer>()?;
            sc.ScrollToVerticalOffset(sc.ScrollableHeight()?)?;
            self.scroll = false;
        }
        let (state, peak) = engine::status();
        if let Some(time) = self.starting {
            if state == 0 && time.elapsed().as_secs() < 3 {
                return Ok(());
            }
            self.starting = None;
            self.update_state(state)?;
            if state == 0 {
                self.text("Hint", "后台启动失败，请检查托盘或重新启动 AutoGG。")?;
            }
        }
        if state != self.state {
            self.update_state(state)?;
        }
        let last = self.peak;
        self.peak = if state == engine::RUNNING {
            peak.max(self.peak * 0.78)
        } else {
            0.
        };
        if self.peak < 0.001 {
            self.peak = 0.;
        }
        if self.peak != last {
            let db = 20. * self.peak.log10();
            self.meter.SetValue2((db + 60.).clamp(0., 60.) as f64)?;
            self.level.SetText(&HSTRING::from(if db.is_finite() {
                format!("{db:.1} dBFS")
            } else {
                "−∞ dBFS".into()
            }))?;
        }
        Ok(())
    }
    fn init(&mut self) -> Result<()> {
        let presets = self.get::<ComboBox>("Preset")?;
        for (name, _) in PRESETS {
            append(&presets, name)?;
        }
        let driver = self.get::<ComboBox>("Driver")?;
        append(&driver, "SteelSeries Sonar")?;
        append(&driver, "VB-CABLE")?;
        self.refresh()?;
        self.sync_eq()?;
        self.update_state(engine::status().0)?;
        for id in [
            "Power", "Reset", "Mute", "Refresh", "Manage", "Setup", "Undo", "Sound",
        ] {
            self.get::<Button>(id)?
                .Click(&RoutedEventHandler::new(move |_, _| {
                    dispatch(|p| p.click(id))
                }))?;
        }
        for id in ["Preset", "Input", "Driver"] {
            self.get::<ComboBox>(id)?
                .SelectionChanged(&SelectionChangedEventHandler::new(move |_, _| {
                    dispatch(|p| p.select(id))
                }))?;
        }
        for i in 0..=PRE {
            self.get::<Slider>(&format!("S{i}"))?.ValueChanged(
                &RangeBaseValueChangedEventHandler::new(move |_, _| dispatch(|p| p.change_eq(i))),
            )?;
        }
        self.get::<ToggleSwitch>("Eq")?
            .Toggled(&RoutedEventHandler::new(|_, _| {
                dispatch(|p| {
                    p.settings.params[BYPASS] = (!p.get::<ToggleSwitch>("Eq")?.IsOn()?) as i32;
                    p.sync_eq()?;
                    p.save()
                })
            }))?;
        self.timer.SetInterval(TimeSpan { Duration: 660000 })?;
        self.timer.SetIsRepeating(true)?;
        self.timer.Tick(
            &TypedEventHandler::<DispatcherQueueTimer, IInspectable>::new(|_, _| {
                dispatch(Panel::tick)
            }),
        )?;
        self.root
            .SizeChanged(&SizeChangedEventHandler::new(|_, _| {
                dispatch(|p| {
                    let sc = p.root.cast::<ScrollViewer>()?;
                    let narrow = p.root.ActualWidth()? < 748.;
                    sc.SetHorizontalScrollMode(if narrow {
                        ScrollMode::Enabled
                    } else {
                        ScrollMode::Disabled
                    })?;
                    sc.SetHorizontalScrollBarVisibility(if narrow {
                        ScrollBarVisibility::Auto
                    } else {
                        ScrollBarVisibility::Disabled
                    })?;
                    p.get::<FrameworkElement>("Page")?.SetMaxWidth(if narrow {
                        748.
                    } else {
                        1180.
                    })
                })
            }))?;
        if !cfg!(test) {
            self.timer.Start()?;
            self._window.Activate()?;
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
        Ok(())
    }
}

pub fn show() -> Result<()> {
    let window = Window::new()?;
    use naui_winui3::Microsoft::UI::Windowing::{AppWindow, AppWindowClosingEventArgs};
    window.AppWindow()?.Closing(
        &TypedEventHandler::<AppWindow, AppWindowClosingEventArgs>::new(|_, _| {
            UI.with(|s| {
                if let Ok(mut slot) = s.try_borrow_mut()
                    && let Some(p) = slot.take()
                {
                    let _ = p.timer.Stop();
                }
            });
            Ok(())
        }),
    )?;
    window.SetTitle(h!("AutoGG · 麦克风均衡器"))?;
    if let Ok(mica) = MicaBackdrop::new() {
        let _ = window.SetSystemBackdrop(&mica);
    }
    let root = layout()?;
    window.SetContent(&root)?;
    let hwnd = position(&window)?;
    let timer = DispatcherQueue::GetForCurrentThread()?.CreateTimer()?;
    let meter = root.FindName(h!("Meter"))?.cast()?;
    let level = root.FindName(h!("Level"))?.cast()?;
    let mut panel = Panel {
        _window: window,
        hwnd,
        root,
        timer,
        settings: Settings::read().unwrap_or_default(),
        devices: vec![],
        ready: false,
        state: 0,
        peak: 0.,
        meter,
        level,
        starting: None,
        scroll: false,
    };
    panel.init()?;
    UI.with(|s| s.replace(Some(panel)));
    #[cfg(test)]
    check_layout()?;
    Ok(())
}

#[cfg(test)]
fn check_layout() -> Result<()> {
    use windows::Foundation::{Rect, Size};
    UI.with(|s| {
        let (root, preset, slider, eq) = {
            let ui = s.borrow();
            let p = ui.as_ref().unwrap();
            (
                p.root.clone(),
                p.get::<ComboBox>("Preset")?,
                p.get::<Slider>("S5")?,
                p.get::<ToggleSwitch>("Eq")?,
            )
        };
        for (w, h) in [(922., 746.), (748., 620.), (1140., 900.)] {
            root.Measure(Size {
                Width: w,
                Height: h,
            })?;
            root.Arrange(Rect {
                X: 0.,
                Y: 0.,
                Width: w,
                Height: h,
            })?;
            root.UpdateLayout()?;
            let sc = root.cast::<ScrollViewer>()?;
            eprintln!(
                "layout {w} x {h} content {} x {}",
                sc.ExtentWidth()?,
                sc.ExtentHeight()?
            );
            for id in [
                "Page", "Input", "Output", "Power", "Eq", "S0", "S9", "S10", "V10", "Chart",
                "Manage",
            ] {
                let node = root
                    .FindName(&HSTRING::from(id))?
                    .cast::<FrameworkElement>()?;
                let (width, height) = (node.ActualWidth()?, node.ActualHeight()?);
                eprintln!("{id}: {width} x {height}");
                if width < 1. || height < 1. {
                    return Err(Error::new(E_FAIL, format!("{id} zero layout")));
                }
                if width > w as f64 + 1. || (id == "Manage" && width < 70.) {
                    return Err(Error::new(E_FAIL, format!("{id} unexpected width")));
                }
            }
        }
        preset.SetSelectedIndex(0)?;
        preset.SetSelectedIndex(1)?;
        if s.borrow().as_ref().unwrap().settings.params[..=PRE] != PRESETS[1].1 {
            return Err(Error::new(E_FAIL, "preset event"));
        }
        slider.SetValue2(7.)?;
        if preset.SelectedIndex()? != PRESETS.len() as i32
            || s.borrow().as_ref().unwrap().settings.params[5] != 7
        {
            return Err(Error::new(E_FAIL, "slider event"));
        }
        preset.SetSelectedIndex(0)?;
        preset.SetSelectedIndex(PRESETS.len() as i32)?;
        if slider.Value()? != 7. {
            return Err(Error::new(E_FAIL, "custom preset recall"));
        }
        eq.SetIsOn(true)?;
        eq.SetIsOn(false)?;
        if s.borrow().as_ref().unwrap().settings.params[BYPASS] != 1 {
            return Err(Error::new(E_FAIL, "bypass event"));
        }
        let mut p = s.replace(None).unwrap();
        p.click("Manage")?;
        p.click("Mute")?;
        p.click("Reset")?;
        p._window.Close()?;
        eprintln!("Native controls passed");
        Ok(())
    })
}
