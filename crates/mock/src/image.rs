//! Procedural photos: smooth 3-point gradients + subtle noise. Runs on worker threads.

use crate::Rng;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aspect {
    Square,
    Portrait,
    Landscape,
    Story,
    /// A real photo's own width / height (live data).
    Exact(f32),
}

impl Aspect {
    /// width / height
    pub fn ratio(self) -> f32 {
        match self {
            Aspect::Square => 1.0,
            Aspect::Portrait => 4.0 / 5.0,
            Aspect::Landscape => 16.0 / 9.0,
            Aspect::Story => 9.0 / 16.0,
            Aspect::Exact(r) => r,
        }
    }
}

pub const ASPECTS: &[Aspect] = &[Aspect::Square, Aspect::Portrait, Aspect::Landscape, Aspect::Story];

fn hsl(h: f32, s: f32, l: f32) -> [f32; 3] {
    let a = s * l.min(1.0 - l);
    let f = |n: f32| {
        let k = (n + h * 12.0) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    [f(0.0), f(8.0), f(4.0)]
}

/// RGBA8 pixels, row-major, `w * h * 4` bytes. Rendered directly at display size.
pub fn render_gradient(seed: u64, w: u32, h: u32) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let base = rng.unit();
    let cols: Vec<[f32; 3]> = (0..3)
        .map(|i| hsl((base + i as f32 * (0.08 + rng.unit() * 0.12)) % 1.0, 0.45 + rng.unit() * 0.35, 0.35 + rng.unit() * 0.35))
        .collect();
    let pts: Vec<(f32, f32)> = (0..3).map(|_| (rng.unit(), rng.unit())).collect();
    let mut out = vec![0u8; (w * h * 4) as usize];
    let mut noise = seed | 1;
    let (fw, fh) = (w.max(1) as f32, h.max(1) as f32);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / fw, y as f32 / fh);
            // Inverse-distance blend of three colour points → smooth, photo-like gradient.
            let mut acc = [0.0f32; 3];
            let mut wsum = 0.0;
            for (c, p) in cols.iter().zip(&pts) {
                let d = (u - p.0).powi(2) + (v - p.1).powi(2) + 0.02;
                let wt = 1.0 / (d * d);
                wsum += wt;
                for k in 0..3 {
                    acc[k] += c[k] * wt;
                }
            }
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            let n = ((noise >> 56) as f32 / 255.0 - 0.5) * 0.035;
            let i = ((y * w + x) * 4) as usize;
            for k in 0..3 {
                out[i + k] = ((acc[k] / wsum + n).clamp(0.0, 1.0) * 255.0) as u8;
            }
            out[i + 3] = 255;
        }
    }
    out
}
