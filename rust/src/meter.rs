//! The microphone's level for the menu's visualizer: Windows' own peak meter of the default recording device
//! (IAudioMeterInformation). Nothing is captured by us; the meter moves while something records from the
//! microphone (the voice chat, ffmpeg), so it is flat while paused. Use it on one thread (COM, apartment of that
//! thread).

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

pub struct Meter {
    meter: Option<IAudioMeterInformation>,
    got: Option<Instant>,
}

impl Meter {
    pub fn new() -> Meter {
        Meter { meter: None, got: None }
    }

    fn open() -> Option<IAudioMeterInformation> {
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eCapture, eConsole).ok()?;
            dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok()
        }
    }

    /// The peak since the last call, 0..1 (the default device is looked up again every 5 s, in case it changed).
    pub fn peak(&mut self) -> f32 {
        if self.got.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            self.meter = Meter::open();
            self.got = Some(Instant::now());
        }
        match &self.meter {
            Some(m) => unsafe { m.GetPeakValue().unwrap_or(0.0) },
            None => 0.0,
        }
    }
}
