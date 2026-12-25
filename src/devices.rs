//! Windows Core Audio endpoints. Only recognised pairs can be a destination.
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Devices::FunctionDiscovery::{
            PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName, PKEY_DeviceInterface_FriendlyName,
        },
        Foundation::PROPERTYKEY,
        Media::Audio::*,
        System::{
            Com::{StructuredStorage::*, *},
            Variant::VT_LPWSTR,
        },
        UI::Shell::PropertiesSystem::IPropertyStore,
    },
    core::*,
};

pub const NAME: &str = "AutoGG";
const SONAR: &str = "SteelSeries Sonar - Microphone";
const SLOT: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xf141e7cc_921b_466d_802f_879d6d4aec17),
    pid: 1,
};
const DRIVER: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xb3f8fa53_0004_438e_9003_51a46e139bfc),
    pid: 6,
};

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub desc: String,
    pub adapter: String,
    pub slot: String,
    pub active: bool,
    pub capture: bool,
    pub default: bool,
}

impl Device {
    pub fn sonar(&self) -> bool {
        self.adapter.contains("SteelSeries Sonar")
            && (self.slot == "ChatCapture" || self.desc == SONAR)
    }
    pub fn cable(&self) -> bool {
        self.adapter.contains("VB-Audio Virtual Cable")
            && (self.desc == "CABLE Input" || self.desc == "CABLE Output" || self.desc == NAME)
    }
    pub fn source(&self) -> bool {
        self.active
            && self.capture
            && !self.sonar()
            && !self.cable()
            && !self.name.starts_with(NAME)
    }
}

pub fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn take(p: PWSTR) -> String {
    unsafe {
        if p.is_null() {
            return String::new();
        }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        s
    }
}

fn property(store: &IPropertyStore, key: &PROPERTYKEY) -> String {
    unsafe {
        let Ok(mut v) = store.GetValue(key) else {
            return String::new();
        };
        let s = PropVariantToStringAlloc(&v).map(take).unwrap_or_default();
        let _ = PropVariantClear(&mut v);
        s
    }
}

pub fn list() -> Result<Vec<Device>> {
    let en = enumerator()?;
    let mut all = vec![];
    unsafe {
        for flow in [eCapture, eRender] {
            let items = en.EnumAudioEndpoints(flow, DEVICE_STATE(3))?;
            let def = en
                .GetDefaultAudioEndpoint(flow, eConsole)
                .and_then(|d| d.GetId())
                .map(take)
                .unwrap_or_default();
            for i in 0..items.GetCount()? {
                let d = items.Item(i)?;
                let Ok(store) = d.OpenPropertyStore(STGM_READ) else {
                    continue;
                };
                let id = take(d.GetId()?);
                let mut adapter = property(&store, &PKEY_DeviceInterface_FriendlyName);
                if adapter.is_empty() {
                    adapter = property(&store, &DRIVER);
                }
                all.push(Device {
                    default: id == def,
                    id,
                    name: property(&store, &PKEY_Device_FriendlyName),
                    desc: property(&store, &PKEY_Device_DeviceDesc),
                    adapter,
                    slot: property(&store, &SLOT),
                    active: d.GetState()? == DEVICE_STATE_ACTIVE,
                    capture: flow == eCapture,
                });
            }
        }
    }
    all.sort_by_key(|d| !d.default);
    Ok(all)
}

pub fn pair(all: &[Device], cable: bool) -> Option<(&Device, &Device)> {
    let get = |capture| {
        all.iter()
            .find(|d| d.capture == capture && if cable { d.cable() } else { d.sonar() })
    };
    Some((get(false)?, get(true)?))
}

// IPolicyConfig (Windows 10/11, undocumented). The endpoint ID comes only
// from a detected virtual pair. Default changes by Windows are rolled back.
#[repr(C)]
pub struct PolicyTable {
    _base: IUnknown_Vtbl,
    _unused: [usize; 9],
    set: unsafe extern "system" fn(
        *mut std::ffi::c_void,
        PCWSTR,
        i32,
        *const PROPERTYKEY,
        *mut PROPVARIANT,
    ) -> HRESULT,
    default: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
    visibility: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, i32) -> HRESULT,
}
windows_core::imp::define_interface!(Policy, PolicyTable, 0xf8679f50_850a_41cf_9c72_430f290290c8);

fn policy(d: &Device) -> Result<Policy> {
    if !d.sonar() && !d.cable() {
        return Err(Error::new(HRESULT(0x80070057u32 as i32), "不支持此设备"));
    }
    unsafe {
        CoCreateInstance(
            &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
            None,
            CLSCTX_ALL,
        )
    }
}

fn enable(d: &Device, yes: bool) -> Result<()> {
    let p = policy(d)?;
    let id = HSTRING::from(&d.id);
    unsafe { (p.vtable().visibility)(p.as_raw(), PCWSTR(id.as_ptr()), yes.into()).ok() }
}

fn rename(d: &Device, name: &str) -> Result<()> {
    if !d.capture {
        return Err(Error::from_hresult(HRESULT(0x80070057u32 as i32)));
    }
    let p = policy(d)?;
    let id = HSTRING::from(&d.id);
    let text: Vec<u16> = name.encode_utf16().chain([0]).collect();
    // IPolicyConfig may replace the in/out PROPVARIANT and free the original LPWSTR.
    let ptr = unsafe { CoTaskMemAlloc(text.len() * 2) }.cast::<u16>();
    if ptr.is_null() {
        return Err(failure("内存不足"));
    }
    unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), ptr, text.len()) };
    let mut v = PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_LPWSTR,
                Anonymous: PROPVARIANT_0_0_0 {
                    pwszVal: PWSTR(ptr),
                },
                ..Default::default()
            }),
        },
    };
    let hr = unsafe {
        (p.vtable().set)(
            p.as_raw(),
            PCWSTR(id.as_ptr()),
            0,
            &PKEY_Device_DeviceDesc,
            &mut v,
        )
    };
    unsafe {
        PropVariantClear(&mut v)?;
    }
    hr.ok()
}

pub fn folder() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("AutoGG")
}

fn failure(msg: &str) -> Error {
    Error::new(HRESULT(0x80004005u32 as i32), msg)
}
fn backup(cable: bool) -> std::path::PathBuf {
    folder().join(if cable { "cable.txt" } else { "sonar.txt" })
}
pub fn installed(cable: bool) -> bool {
    backup(cable).is_file()
}

fn defaults() -> Result<Vec<(EDataFlow, ERole, String)>> {
    let en = enumerator()?;
    let mut ids = vec![];
    for f in [eCapture, eRender] {
        for r in [eConsole, eMultimedia, eCommunications] {
            if let Ok(p) = unsafe { en.GetDefaultAudioEndpoint(f, r).and_then(|d| d.GetId()) } {
                ids.push((f, r, take(p)))
            }
        }
    }
    Ok(ids)
}

fn preserve(old: &[(EDataFlow, ERole, String)], out: &Device, mic: &Device) -> Result<()> {
    let p = policy(mic)?;
    for (f, r, id) in defaults()? {
        if id != mic.id && id != out.id {
            continue;
        }
        if let Some((_, _, orig)) = old.iter().find(|(flow, role, _)| *flow == f && *role == r)
            && *orig != id
        {
            let text = HSTRING::from(orig);
            unsafe {
                (p.vtable().default)(p.as_raw(), PCWSTR(text.as_ptr()), r).ok()?;
            }
        }
    }
    Ok(())
}

pub fn configure(cable: bool, undo: bool) -> Result<()> {
    let all = list()?;
    let (out, mic) = pair(&all, cable).ok_or_else(|| failure("没有找到虚拟音频通道"))?;
    let old = defaults()?;
    let path = backup(cable);
    if !path.exists() && !undo {
        std::fs::create_dir_all(folder()).map_err(|_| failure("无法创建设置目录"))?;
        std::fs::write(
            &path,
            format!(
                "{}\n{}\n{}\n{}\n{}",
                out.id, mic.id, out.active, mic.active, mic.desc
            ),
        )
        .map_err(|_| failure("无法备份设备设置"))?;
    }
    let saved = std::fs::read_to_string(&path).map_err(|_| failure("无法读取设备备份"))?;
    let parts: Vec<_> = saved.lines().collect();
    if parts.len() != 5 || parts[0] != out.id || parts[1] != mic.id {
        return Err(failure("驱动已变更，请先检查原来的设备备份"));
    }
    let restore = || -> Result<()> {
        let now = list()?;
        let (o, m) = pair(&now, cable).ok_or_else(|| failure("设备不可用"))?;
        if m.desc == NAME {
            rename(m, parts[4])?;
        }
        if m.active && parts[3] == "false" {
            enable(m, false)?;
        }
        if o.active && parts[2] == "false" {
            enable(o, false)?;
        }
        std::fs::remove_file(&path).map_err(|_| failure("清理备份失败"))?;
        Ok(())
    };
    if undo {
        return restore();
    }
    let install = || -> Result<()> {
        for d in [out, mic] {
            if !d.active {
                enable(d, true)?;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        preserve(&old, out, mic)?;
        if mic.desc != NAME {
            rename(mic, NAME)?;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        preserve(&old, out, mic)?;
        let now = list()?;
        if !pair(&now, cable).is_some_and(|(o, m)| o.active && m.active && m.name.starts_with(NAME))
        {
            return Err(failure("Windows 未应用设备名称，请检查声音设置"));
        }
        Ok(())
    };
    if let Err(e) = install() {
        let _ = restore();
        return Err(e);
    }
    Ok(())
}
