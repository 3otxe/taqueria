//! Media helpers for sending: a still frame from a video and voice-note recording. All calls block;
//! run them off the UI thread.

use std::path::PathBuf;

use super::{ffi, media::Frame};

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join("taqueria");
    let _ = std::fs::create_dir_all(&d);
    d.join(name)
}

fn path(p: &std::path::Path) -> std::ffi::CString {
    ffi::c(&p.to_string_lossy())
}

/// First frame of an Instagram-CDN video, scaled to fit `max` px on its long side, as BGRA.
pub fn thumbnail(url: &str, max: u32) -> Result<Frame, String> {
    use std::hash::{Hash, Hasher};
    let bytes = crate::cdn::get(url)?;
    // Unique per URL so parallel calls don't share a file.
    let mut h = std::collections::hash_map::DefaultHasher::new();
    url.hash(&mut h);
    let file = temp(&format!("thumb-{:x}.mp4", h.finish()));
    std::fs::write(&file, &bytes).map_err(|e| e.to_string())?;
    let (mut width, mut height, mut len) = (0, 0, 0);
    let out = unsafe { ffi::taq_thumbnail(path(&file).as_ptr(), max, &mut width, &mut height, &mut len) };
    let _ = std::fs::remove_file(&file);
    Ok(Frame { width, height, bgra: ffi::bytes(out, len).ok_or("no frame in the video")?, seq: 1 })
}

/// A voice note being recorded.
pub struct Recorder {
    wav: PathBuf,
    started: std::time::Instant,
}

/// A finished voice note, ready to upload.
pub struct VoiceClip {
    pub m4a: Vec<u8>,
    /// Loudness 0..1, `WAVE_RATE` values per second (Instagram's waveform).
    pub amplitudes: Vec<f32>,
    pub duration_ms: u64,
}

pub use crate::wave::{WAVE_RATE, waveform};

impl Recorder {
    /// Start recording from the default microphone; macOS asks for permission the first time.
    pub fn start() -> Result<Recorder, String> {
        let wav = temp("voice.wav");
        match unsafe { ffi::taq_record(path(&wav).as_ptr()) } {
            0 => Ok(Recorder { wav, started: std::time::Instant::now() }),
            1 => Err("Microphone access is off (System Settings → Privacy & Security → Microphone).".into()),
            _ => Err("couldn't start recording".into()),
        }
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Stop, then build the waveform and the M4A file.
    pub fn finish(self) -> Result<VoiceClip, String> {
        unsafe { ffi::taq_record_stop() };
        let wav = std::fs::read(&self.wav).map_err(|e| e.to_string())?;
        let (amplitudes, duration_ms) = waveform(&wav).ok_or("couldn't read the recording")?;
        let file = self.wav.with_extension("m4a");
        let ok = unsafe { ffi::taq_to_m4a(path(&self.wav).as_ptr(), path(&file).as_ptr()) };
        let m4a = std::fs::read(&file).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&self.wav);
        let _ = std::fs::remove_file(&file);
        if ok { Ok(VoiceClip { m4a: m4a?, amplitudes, duration_ms }) } else { Err("can't convert the recording".into()) }
    }
}
