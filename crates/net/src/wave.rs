//! A voice note's waveform, from its WAV recording.

pub const WAVE_RATE: f32 = 10.0;

/// From a 16-bit PCM WAV: RMS loudness per 1/`WAVE_RATE` s, normalized so the loudest is 1, and
/// the duration.
pub fn waveform(wav: &[u8]) -> Option<(Vec<f32>, u64)> {
    let mut i = 12;
    let (mut channels, mut rate, mut bits, mut data) = (1u16, 0u32, 16u16, None);
    while i + 8 <= wav.len() {
        let id = &wav[i..i + 4];
        let len = u32::from_le_bytes(wav[i + 4..i + 8].try_into().ok()?) as usize;
        let body = &wav[i + 8..(i + 8 + len).min(wav.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                channels = u16::from_le_bytes([body[2], body[3]]).max(1);
                rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
                bits = u16::from_le_bytes([body[14], body[15]]);
            }
            b"data" => data = Some(body),
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
    let data = data?;
    if bits != 16 || rate == 0 {
        return None;
    }
    let frame = 2 * channels as usize;
    let frames = data.len() / frame;
    let per = ((rate as f32 / WAVE_RATE) as usize).max(1);
    let mut amps: Vec<f32> = data
        .chunks(per * frame)
        .map(|c| {
            let n = c.len() / 2;
            let sum: f64 = c.chunks_exact(2).map(|s| (i16::from_le_bytes([s[0], s[1]]) as f64 / 32768.).powi(2)).sum();
            (sum / n.max(1) as f64).sqrt() as f32
        })
        .collect();
    let peak = amps.iter().cloned().fold(0f32, f32::max);
    if peak > 0. {
        amps.iter_mut().for_each(|a| *a = (*a / peak).clamp(0., 1.));
    }
    Some((amps, frames as u64 * 1000 / rate as u64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut v = b"RIFF\0\0\0\0WAVE".to_vec();
        v.extend(b"fmt ");
        v.extend(16u32.to_le_bytes());
        v.extend(1u16.to_le_bytes()); // PCM
        v.extend(1u16.to_le_bytes()); // mono
        v.extend(rate.to_le_bytes());
        v.extend((rate * 2).to_le_bytes());
        v.extend(2u16.to_le_bytes());
        v.extend(16u16.to_le_bytes());
        v.extend(b"data");
        v.extend((data.len() as u32).to_le_bytes());
        v.extend(data);
        v
    }

    #[test]
    fn waveform_buckets_and_duration() {
        // 1 s at 1000 Hz: first half silent, second half loud → 10 buckets, last ones at 1.
        let mut s = vec![0i16; 500];
        s.extend(std::iter::repeat_n(16000i16, 500));
        let (a, ms) = waveform(&wav(&s, 1000)).unwrap();
        assert_eq!((a.len(), ms), (10, 1000));
        assert_eq!((a[0], a[9]), (0.0, 1.0));
    }
}
