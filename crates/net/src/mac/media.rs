//! Video and audio through AVPlayer: macOS downloads, decodes (in hardware) and scales; new frames
//! arrive as BGRA bytes of the size Lumen shows them at.

use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use super::ffi;

/// One decoded frame, BGRA, `width * 4` bytes per row.
#[derive(Clone)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Increments per frame, so the UI only rebuilds its image when it changed.
    pub seq: u64,
}

pub(super) struct Shared {
    /// The newest frame, until the UI takes it.
    frame: Mutex<Option<Frame>>,
    seq: AtomicU64,
    on_frame: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    pub(super) fn frame(&self, width: u32, height: u32, stride: usize, base: *const u8) {
        let row = width as usize * 4;
        let mut bgra = Vec::with_capacity(row * height as usize);
        for y in 0..height as usize {
            // SAFETY: Swift holds the pixel buffer locked for the call; it has `height` rows of `stride`.
            bgra.extend_from_slice(unsafe { std::slice::from_raw_parts(base.add(y * stride), row) });
        }
        // Store first, then publish the number, so a reader that sees it finds the frame.
        let next = self.seq.load(Ordering::Relaxed) + 1;
        *self.frame.lock().unwrap() = Some(Frame { width, height, bgra, seq: next });
        self.seq.store(next, Ordering::Release);
        (self.on_frame)();
    }
}

/// A playing (or paused) video or sound. Dropping it stops playback.
pub struct Player {
    player: *mut c_void,
    shared: Arc<Shared>,
}

// SAFETY: AVPlayer's calls used here are safe from any thread; frames go through `Shared`.
unsafe impl Send for Player {}
unsafe impl Sync for Player {}

impl Player {
    /// Audio only (voice notes, music previews). Starts playing.
    pub fn audio(url: &str, looping: bool) -> Result<Player, String> {
        let p = Self::open(allowed(url)?, 0, 0, looping, || {})?;
        p.play();
        Ok(p)
    }

    /// Video drawn at `width × height` px, paused on its first frame until [`Player::play`].
    /// `on_frame` runs on a worker thread after each new frame; forward it, don't block.
    pub fn video(url: &str, width: u32, height: u32, looping: bool, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Player, String> {
        Self::open(allowed(url)?, width.clamp(16, 1920), height.clamp(16, 1920), looping, on_frame)
    }

    /// A sound compiled into the app, written to the temp folder once.
    pub fn bundled(name: &str, bytes: &[u8], looping: bool) -> Result<Player, String> {
        let path = std::env::temp_dir().join(format!("taqueria-{name}"));
        if std::fs::metadata(&path).map(|m| m.len()).ok() != Some(bytes.len() as u64) {
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
        }
        let p = Self::open(&path.to_string_lossy(), 0, 0, looping, || {})?;
        p.play();
        Ok(p)
    }

    fn open(url: &str, width: u32, height: u32, looping: bool, on_frame: impl Fn() + Send + Sync + 'static) -> Result<Player, String> {
        let shared = Arc::new(Shared { frame: Mutex::default(), seq: AtomicU64::new(0), on_frame: Box::new(on_frame) });
        // Swift's reference, given back in `taqr_player_gone`.
        let ctx = Arc::into_raw(shared.clone());
        let player = unsafe { ffi::taq_player_new(ffi::c(url).as_ptr(), width, height, looping, ctx as usize) };
        if player.is_null() {
            drop(unsafe { Arc::from_raw(ctx) });
            return Err("can't open the media".into());
        }
        Ok(Player { player, shared })
    }

    /// Take the newest frame (videos only); None until a newer one arrives.
    pub fn take_frame(&self) -> Option<Frame> {
        self.shared.frame.lock().unwrap().take()
    }

    /// Sequence number of the newest frame (0 before the first), without touching the pixels.
    pub fn frame_seq(&self) -> u64 {
        self.shared.seq.load(Ordering::Acquire)
    }

    pub fn play(&self) {
        unsafe { ffi::taq_player_play(self.player) }
    }

    pub fn pause(&self) {
        unsafe { ffi::taq_player_pause(self.player) }
    }

    pub fn is_playing(&self) -> bool {
        unsafe { ffi::taq_player_playing(self.player) }
    }

    pub fn set_muted(&self, muted: bool) {
        unsafe { ffi::taq_player_mute(self.player, muted) }
    }

    /// 0.0 – 1.0.
    pub fn set_volume(&self, v: f32) {
        unsafe { ffi::taq_player_volume(self.player, v.clamp(0., 1.)) }
    }

    pub fn is_muted(&self) -> bool {
        unsafe { ffi::taq_player_muted(self.player) }
    }

    /// Jump to `ms` from the start.
    pub fn seek(&self, ms: u64) {
        unsafe { ffi::taq_player_seek(self.player, ms) }
    }

    /// (position, duration) in ms; duration 0 until known.
    pub fn progress(&self) -> (u64, u64) {
        let (mut pos, mut dur) = (0, 0);
        unsafe { ffi::taq_player_progress(self.player, &mut pos, &mut dur) };
        (pos, dur)
    }

    /// Played to the end (non-looping).
    pub fn ended(&self) -> bool {
        let (pos, dur) = self.progress();
        dur > 0 && pos + 150 >= dur && !self.is_playing()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe { ffi::taq_player_close(self.player) }
    }
}

/// Only Instagram's CDN: the URL comes from Instagram data, macOS fetches it directly.
fn allowed(url: &str) -> Result<&str, String> {
    crate::cdn::allowed(url).map(|_| url).ok_or_else(|| "refusing media from another host".to_owned())
}
