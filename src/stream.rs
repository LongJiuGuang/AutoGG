//! Shared-mode WASAPI, float32. Stream handles stay on their COM thread.
use crate::devices::{Device, enumerator};
use windows::{
    Win32::{
        Foundation::*,
        Media::Audio::*,
        System::{Com::*, Threading::*},
    },
    core::*,
};

pub const RATE: u32 = 48_000;
pub struct Event(pub HANDLE);
impl Event {
    pub fn new() -> Result<Self> {
        unsafe { CreateEventW(None, false, false, None).map(Self) }
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub struct Stream {
    client: IAudioClient,
    input: Option<IAudioCaptureClient>,
    output: Option<IAudioRenderClient>,
    pub event: Event,
    pub channels: usize,
    pub capacity: u32,
}

impl Stream {
    pub fn open(dev: &Device) -> Result<Self> {
        if !dev.active || (!dev.capture && !dev.sonar() && !dev.cable()) {
            return Err(Error::new(E_INVALIDARG, "设备不可用"));
        }
        unsafe {
            let endpoint = enumerator()?.GetDevice(&HSTRING::from(&dev.id))?;
            let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
            let mix = client.GetMixFormat()?;
            let channels = (*mix).nChannels;
            CoTaskMemFree(Some(mix.cast()));
            if !(1..=32).contains(&channels) {
                return Err(Error::from_hresult(E_INVALIDARG));
            }
            let fmt = WAVEFORMATEX {
                wFormatTag: 3,
                nChannels: channels,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 4 * channels as u32,
                nBlockAlign: 4 * channels,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            let flags = AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY
                | AUDCLNT_STREAMFLAGS_NOPERSIST;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 0, 0, &fmt, None)?;
            let event = Event::new()?;
            client.SetEventHandle(event.0)?;
            let capacity = client.GetBufferSize()?;
            let (input, output) = if dev.capture {
                (Some(client.GetService()?), None)
            } else {
                (None, Some(client.GetService()?))
            };
            Ok(Self {
                client,
                input,
                output,
                event,
                channels: channels as usize,
                capacity,
            })
        }
    }
    pub fn start(&self) -> Result<()> {
        unsafe { self.client.Start() }
    }
    pub fn drain(&self, mut push: impl FnMut(f32)) -> Result<()> {
        let cap = self
            .input
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        unsafe {
            while cap.GetNextPacketSize()? != 0 {
                let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
                cap.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
                if data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    for _ in 0..n {
                        push(0.)
                    }
                } else {
                    let samples =
                        std::slice::from_raw_parts(data.cast::<f32>(), n as usize * self.channels);
                    for frame in samples.chunks_exact(self.channels) {
                        push(frame.iter().sum::<f32>() / self.channels as f32)
                    }
                }
                cap.ReleaseBuffer(n)?;
            }
        }
        Ok(())
    }
    pub fn fill(&self, mut next: impl FnMut() -> f32) -> Result<()> {
        let render = self
            .output
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        unsafe {
            let n = self
                .capacity
                .saturating_sub(self.client.GetCurrentPadding()?);
            if n > 0 {
                let ptr = render.GetBuffer(n)?;
                let samples =
                    std::slice::from_raw_parts_mut(ptr.cast::<f32>(), n as usize * self.channels);
                for frame in samples.chunks_exact_mut(self.channels) {
                    frame.fill(next())
                }
                render.ReleaseBuffer(n, 0)?;
            }
        }
        Ok(())
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
