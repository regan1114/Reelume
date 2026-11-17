use crate::project::Result;
use std::path::Path;
#[derive(Clone, Default)]
pub struct Rhythm {
    pub energy: f64,
    pub pulse: f64,
    pub bands: [f64; 32],
    pub waveform: [f64; 32],
    pub events: Vec<(f64, f64, u32)>,
}
pub struct Analysis {
    pub start: f64,
    energy: Vec<f64>,
    bands: Vec<[f64; 32]>,
    wave: Vec<[f64; 32]>,
    beats: Vec<(f64, f64, u32)>,
}
impl Analysis {
    pub fn beat_times(&self) -> Vec<f64> {
        self.beats.iter().map(|b| b.0).collect()
    }
    pub fn wav(path: &Path, start: f64) -> Result<Self> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let mut offset = 12;
        let mut samples = vec![];
        while offset + 8 <= data.len() {
            let length =
                u32::from_le_bytes(data[offset + 4..offset + 8].try_into().unwrap()) as usize;
            let end = (offset + 8 + length).min(data.len());
            if &data[offset..offset + 4] == b"data" {
                samples = data[offset + 8..end]
                    .chunks_exact(2)
                    .map(|b| i16::from_le_bytes([b[0], b[1]]) as f64 / 32768.0)
                    .collect();
                break;
            }
            offset += 8 + length + (length % 2);
        }
        Ok(Self::from_samples(&samples, start))
    }
    pub fn from_samples(samples: &[f64], start: f64) -> Self {
        let mut result = Self {
            start,
            energy: vec![],
            bands: vec![],
            wave: vec![],
            beats: vec![],
        };
        let mut ring = [0.0; 512];
        let mut cursor = 0;
        let mut history = vec![];
        let mut last_beat = -1.0;
        let mut bands = [0.0; 32];
        for (index, chunk) in samples.chunks(160).enumerate() {
            let energy =
                (chunk.iter().map(|x| x * x).sum::<f64>() / chunk.len() as f64).sqrt() * 3.0;
            let value = (energy * 255.0).round().clamp(0.0, 255.0);
            for &v in chunk {
                ring[cursor] = v;
                cursor = (cursor + 1) % 512;
            }
            if index % 2 == 0 {
                bands = fft_bands(&ring, cursor);
            }
            let mut wave = [0.0; 32];
            for (i, w) in wave.iter_mut().enumerate() {
                *w = ((0..5)
                    .map(|j| ring[(cursor + 512 - 160 + i * 5 + j) % 512])
                    .sum::<f64>()
                    / 5.0
                    * 2.0)
                    .clamp(-1.0, 1.0);
            }
            let mean = if history.is_empty() {
                0.0
            } else {
                history.iter().sum::<f64>() / history.len() as f64
            };
            let variance = if history.is_empty() {
                0.0
            } else {
                history
                    .iter()
                    .map(|v| {
                        let d = *v - mean;
                        d * d
                    })
                    .sum::<f64>()
                    / history.len() as f64
            };
            let at = index as f64 / 50.0;
            if value > mean + variance.sqrt() * 1.5 + 8.0 && value > 18.0 && at - last_beat > 0.22 {
                last_beat = at;
                result.beats.push((
                    start + at,
                    (value / 100.0).min(1.0),
                    ((start + at) * 1000.0).round() as u32 + index as u32,
                ));
            }
            history.push(value);
            if history.len() > 43 {
                history.remove(0);
            }
            result.energy.push(value / 255.0);
            result.bands.push(bands);
            result.wave.push(wave);
        }
        result
    }
    pub fn at(&self, time: f64, speed: f64) -> Rhythm {
        let point = ((time - self.start) * 50.0).max(0.0);
        let i = point.floor() as usize;
        let mix = point - point.floor();
        let mut r = Rhythm::default();
        r.energy = self.energy.get(i).copied().unwrap_or(0.0);
        for b in 0..32 {
            r.bands[b] = self.bands.get(i).map(|v| v[b]).unwrap_or(0.0) * (1.0 - mix)
                + self.bands.get(i + 1).map(|v| v[b]).unwrap_or(0.0) * mix;
            r.waveform[b] = self.wave.get(i).map(|v| v[b]).unwrap_or(0.0);
        }
        for &(at, strength, key) in &self.beats {
            if at <= time && at >= time - 1.8 / speed.max(0.25) {
                r.events.push((at, strength, key));
                r.pulse = r.pulse.max((-(time - at) * 8.0).exp() * strength);
            }
        }
        r
    }
}
fn fft_bands(ring: &[f64; 512], cursor: usize) -> [f64; 32] {
    let mut re = [0.0; 512];
    let mut im = [0.0; 512];
    for i in 0..512 {
        let reversed = (i as u32).reverse_bits() >> (32 - 9);
        re[reversed as usize] = ring[(cursor + i) % 512]
            * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / 511.0).cos());
    }
    let mut size = 2;
    while size <= 512 {
        let half = size / 2;
        let step = -std::f64::consts::TAU / size as f64;
        for k in 0..half {
            let wr = (k as f64 * step).cos();
            let wi = (k as f64 * step).sin();
            for start in (k..512).step_by(size) {
                let other = start + half;
                let tr = wr * re[other] - wi * im[other];
                let ti = wr * im[other] + wi * re[other];
                re[other] = re[start] - tr;
                im[other] = im[start] - ti;
                re[start] += tr;
                im[start] += ti;
            }
        }
        size *= 2;
    }
    let mut bands = [0.0; 32];
    for (i, b) in bands.iter_mut().enumerate() {
        let lo = (40.0 * 100f64.powf(i as f64 / 32.0) * 512.0 / 8000.0)
            .floor()
            .max(1.0) as usize;
        let hi = (40.0 * 100f64.powf((i + 1) as f64 / 32.0) * 512.0 / 8000.0)
            .ceil()
            .max((lo + 1) as f64)
            .min(256.0) as usize;
        let peak = (lo..hi)
            .map(|bin| re[bin].hypot(im[bin]) / 128.0)
            .fold(0.0, f64::max);
        *b = ((20.0 * peak.max(1e-8).log10() + 65.0) / 65.0).clamp(0.0, 1.0);
    }
    bands
}
