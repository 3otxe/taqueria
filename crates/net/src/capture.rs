//! Media helpers for sending: a still frame from a video (GIF/sticker previews) and voice-note
//! recording (Windows audio capture → WAV → waveform + M4A for upload). All calls block; run
//! them off the UI thread.

use std::path::PathBuf;

use windows::{
    Foundation::TimeSpan,
    Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode},
    Media::{
        Capture::{MediaCapture, MediaCaptureInitializationSettings, StreamingCaptureMode},
        Editing::{MediaClip, MediaComposition, VideoFramePrecision},
        MediaProperties::{AudioEncodingQuality, MediaEncodingProfile},
        Transcoding::MediaTranscoder,
    },
    Storage::{CreationCollisionOption, StorageFile, StorageFolder},
};
use windows_core::HSTRING;

use crate::media::Frame;

fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join("Lumen");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn e(err: windows_core::Error) -> String {
    err.message().to_string()
}

/// First frame of an Instagram-CDN video, scaled to fit `max` px on its long side, as BGRA.
pub fn thumbnail(url: &str, max: u32) -> Result<Frame, String> {
    crate::media::mta();
    let bytes = crate::cdn::get(url)?;
    // Unique per URL so parallel calls don't share a file.
    let name = format!("thumb-{:x}.mp4", {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        url.hash(&mut h);
        h.finish()
    });
    let path = temp_dir().join(name);
    std::fs::write(&path, &bytes).map_err(|x| x.to_string())?;
    let result = (|| -> windows_core::Result<Frame> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref()))?.join()?;
        let clip = MediaClip::CreateFromFileAsync(&file)?.join()?;
        let comp = MediaComposition::new()?;
        comp.Clips()?.Append(&clip)?;
        let props = clip.GetVideoEncodingProperties()?;
        let (vw, vh) = (props.Width()?.max(1), props.Height()?.max(1));
        let scale = max as f32 / vw.max(vh) as f32;
        let (w, h) = (((vw as f32 * scale) as i32).max(1), ((vh as f32 * scale) as i32).max(1));
        let stream = comp.GetThumbnailAsync(TimeSpan { Duration: 0 }, w, h, VideoFramePrecision::NearestFrame)?.join()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
        let pixels = decoder
            .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &BitmapTransform::new()?, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?
            .join()?
            .DetachPixelData()?;
        Ok(Frame { width: decoder.PixelWidth()?, height: decoder.PixelHeight()?, bgra: pixels.to_vec(), seq: 1 })
    })()
    .map_err(e);
    let _ = std::fs::remove_file(&path);
    result
}

/// A voice note being recorded.
pub struct Recorder {
    capture: MediaCapture,
    wav: PathBuf,
    started: std::time::Instant,
}

// SAFETY: MediaCapture is a WinRT object used from MTA threads only (see `media::mta`); the
// recorder is moved to a worker, used there, and never shared.
unsafe impl Send for Recorder {}

/// A finished voice note, ready to upload.
pub struct VoiceClip {
    pub m4a: Vec<u8>,
    /// Loudness 0..1, `WAVE_RATE` values per second (Instagram's waveform).
    pub amplitudes: Vec<f32>,
    pub duration_ms: u64,
}

pub use crate::wave::{WAVE_RATE, waveform};

impl Recorder {
    /// Start recording from the default microphone. Fails if Windows denies microphone access.
    pub fn start() -> Result<Recorder, String> {
        crate::media::mta();
        let dir = temp_dir();
        (|| -> windows_core::Result<Recorder> {
            let capture = MediaCapture::new()?;
            let settings = MediaCaptureInitializationSettings::new()?;
            settings.SetStreamingCaptureMode(StreamingCaptureMode::Audio)?;
            capture.InitializeWithSettingsAsync(&settings)?.join()?;
            let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(dir.to_string_lossy().as_ref()))?.join()?;
            let file = folder.CreateFileAsync(&HSTRING::from("voice.wav"), CreationCollisionOption::ReplaceExisting)?.join()?;
            capture.StartRecordToStorageFileAsync(&MediaEncodingProfile::CreateWav(AudioEncodingQuality::Medium)?, &file)?.join()?;
            Ok(Recorder { capture, wav: dir.join("voice.wav"), started: std::time::Instant::now() })
        })()
        .map_err(|x| {
            if x.code().0 as u32 == 0x8007_0005 {
                "Microphone access is off for desktop apps (Windows Settings → Privacy → Microphone).".to_owned()
            } else {
                e(x)
            }
        })
    }

    pub fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    /// Stop, then build the waveform and the M4A file.
    pub fn finish(self) -> Result<VoiceClip, String> {
        self.capture.StopRecordAsync().map_err(e)?.join().map_err(e)?;
        let _ = self.capture.Close();
        let wav = std::fs::read(&self.wav).map_err(|x| x.to_string())?;
        let (amplitudes, duration_ms) = waveform(&wav).ok_or("couldn't read the recording")?;
        let m4a_path = self.wav.with_extension("m4a");
        (|| -> windows_core::Result<()> {
            let src = StorageFile::GetFileFromPathAsync(&HSTRING::from(self.wav.to_string_lossy().as_ref()))?.join()?;
            let folder = StorageFolder::GetFolderFromPathAsync(&HSTRING::from(temp_dir().to_string_lossy().as_ref()))?.join()?;
            let dst = folder.CreateFileAsync(&HSTRING::from("voice.m4a"), CreationCollisionOption::ReplaceExisting)?.join()?;
            let prepared = MediaTranscoder::new()?.PrepareFileTranscodeAsync(&src, &dst, &MediaEncodingProfile::CreateM4a(AudioEncodingQuality::Medium)?)?.join()?;
            if !prepared.CanTranscode()? {
                return Err(windows_core::Error::new(windows_core::HRESULT(0x8000_4005u32 as i32), "can't convert the recording"));
            }
            prepared.TranscodeAsync()?.join()
        })()
        .map_err(e)?;
        let m4a = std::fs::read(&m4a_path).map_err(|x| x.to_string())?;
        let _ = std::fs::remove_file(&self.wav);
        let _ = std::fs::remove_file(&m4a_path);
        Ok(VoiceClip { m4a, amplitudes, duration_ms })
    }
}
