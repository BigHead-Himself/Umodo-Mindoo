//! What was said, to be heard again. Windows plays it.

#[cfg(windows)]
mod sys {
    use std::path::Path;
    use windows::Foundation::{TimeSpan, Uri};
    use windows::Media::Core::MediaSource;
    use windows::Media::Playback::MediaPlayer;
    use windows::core::HSTRING;

    pub struct Voice(MediaPlayer);

    impl Voice {
        pub fn open(file: &Path) -> Option<Voice> {
            let at: String = file.to_string_lossy().replace('\\', "/").chars().map(|c| if c == ' ' || c == '#' || c == '%' { format!("%{:02X}", c as u32) } else { c.to_string() }).collect();
            let uri = Uri::CreateUri(&HSTRING::from(format!("file:///{at}"))).ok()?;
            let p = MediaPlayer::new().ok()?;
            p.SetAutoPlay(false).ok()?;
            p.SetSource(&MediaSource::CreateFromUri(&uri).ok()?).ok()?;
            Some(Voice(p))
        }

        /// From a moment on, in microseconds from the beginning of the file.
        pub fn play(&self, at: i64, rate: f64) {
            if let Ok(s) = self.0.PlaybackSession() {
                let _ = s.SetPosition(TimeSpan { Duration: at.max(0) * 10 });
                let _ = s.SetPlaybackRate(rate);
            }
            let _ = self.0.Play();
        }

        pub fn stop(&self) {
            let _ = self.0.Pause();
        }

        pub fn volume(&self, v: f64) {
            let _ = self.0.SetVolume(v.clamp(0.0, 1.0));
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub struct Voice;

    impl Voice {
        pub fn open(_: &std::path::Path) -> Option<Voice> {
            None
        }
        pub fn play(&self, _: i64, _: f64) {}
        pub fn stop(&self) {}
        pub fn volume(&self, _: f64) {}
    }
}

pub use sys::Voice;
