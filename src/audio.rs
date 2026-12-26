//! Microphone capture. The stream only exists while recording, so the Windows
//! microphone indicator is off the rest of the time.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

pub const RATE: u32 = 16_000;
pub const BARS: usize = 11;

#[derive(Default)]
struct Shared {
    mono: Vec<f32>,
    failed: bool,
}

pub struct Recorder {
    _stream: Option<cpal::Stream>,
    shared: Arc<Mutex<Shared>>,
    rate: u32,
}

/// Cheap handle for the overlay to read the current level from.
#[derive(Clone)]
pub struct Meter {
    shared: Arc<Mutex<Shared>>,
    rate: u32,
}

pub fn input_devices() -> Vec<String> {
    let mut v: Vec<String> = cpal::default_host()
        .input_devices()
        .map(|d| d.map(|d| d.to_string()).collect())
        .unwrap_or_default();
    v.sort();
    v.dedup();
    v
}

impl Recorder {
    pub fn start(name: &str) -> Result<Self, String> {
        // Test hook: feed a WAV file in real time instead of the microphone.
        if let Some(path) = std::env::var_os("WHISPREPLY_FAKE_MIC") {
            return Self::fake(std::path::Path::new(&path));
        }
        let host = cpal::default_host();
        let dev = (!name.is_empty())
            .then(|| host.input_devices().ok()?.find(|d| d.to_string() == name))
            .flatten()
            .or_else(|| host.default_input_device())
            .ok_or("Kein Mikrofon gefunden")?;
        let cfg = dev.default_input_config().map_err(|e| format!("Mikrofon nicht verfügbar: {e}"))?;
        let (ch, rate) = (cfg.channels() as usize, cfg.sample_rate());
        let shared = Arc::new(Mutex::new(Shared::default()));

        macro_rules! build {
            ($t:ty, $conv:expr) => {{
                let (s, e) = (shared.clone(), shared.clone());
                dev.build_input_stream(
                    cfg.config(),
                    move |data: &[$t], _: &_| {
                        let mut s = s.lock().unwrap();
                        s.mono.extend(data.chunks_exact(ch).map(|f| f.iter().map(|&x| $conv(x)).sum::<f32>() / ch as f32));
                    },
                    move |err| {
                        crate::log(&format!("audio stream: {err}"));
                        // Buffer glitches are harmless, a vanished device is not.
                        use cpal::ErrorKind::*;
                        if matches!(err.kind(), DeviceNotAvailable | StreamInvalidated | PermissionDenied) {
                            e.lock().unwrap().failed = true;
                        }
                    },
                    None,
                )
            }};
        }
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => build!(f32, |x: f32| x),
            cpal::SampleFormat::I16 => build!(i16, |x: i16| x as f32 / 32768.0),
            cpal::SampleFormat::I32 => build!(i32, |x: i32| x as f32 / 2147483648.0),
            f => return Err(format!("Nicht unterstütztes Audioformat {f}")),
        }
        .map_err(|e| format!("Mikrofon konnte nicht geöffnet werden: {e}"))?;
        stream.play().map_err(|e| format!("Mikrofon konnte nicht gestartet werden: {e}"))?;
        Ok(Self { _stream: Some(stream), shared, rate })
    }

    fn fake(path: &std::path::Path) -> Result<Self, String> {
        let pcm = read_wav(&std::fs::read(path).map_err(|e| e.to_string())?)?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let weak = Arc::downgrade(&shared);
        std::thread::spawn(move || {
            for chunk in pcm.chunks(RATE as usize / 100) {
                let Some(s) = weak.upgrade() else { return };
                s.lock().unwrap().mono.extend_from_slice(chunk);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        });
        Ok(Self { _stream: None, shared, rate: RATE })
    }

    pub fn meter(&self) -> Meter {
        Meter { shared: self.shared.clone(), rate: self.rate }
    }

    /// Stops the stream and returns 16 kHz mono audio.
    pub fn finish(self) -> Vec<f32> {
        let Self { _stream, shared, rate } = self;
        drop(_stream);
        let mono = std::mem::take(&mut shared.lock().unwrap().mono);
        resample(&mono, rate)
    }
}

impl Meter {
    pub fn seconds(&self) -> f32 {
        self.shared.lock().unwrap().mono.len() as f32 / self.rate as f32
    }

    pub fn failed(&self) -> bool {
        self.shared.lock().unwrap().failed
    }

    /// Bar heights 0..1, loudest speech bands in the middle.
    pub fn bars(&self) -> [f32; BARS] {
        let n = (self.rate / 32) as usize; // ~31 ms
        let tail: Vec<f32> = {
            let s = self.shared.lock().unwrap();
            s.mono[s.mono.len().saturating_sub(n)..].to_vec()
        };
        spectrum(&tail, self.rate)
    }
}

fn spectrum(x: &[f32], rate: u32) -> [f32; BARS] {
    let mut out = [0.0; BARS];
    if x.len() < 64 {
        return out;
    }
    let n = x.len() as f32;
    // Speech energy falls with frequency; the gain evens the bars out.
    const BANDS: [(f32, f32); 6] = [(170.0, 1.0), (300.0, 1.1), (520.0, 1.3), (900.0, 1.9), (1600.0, 2.8), (2800.0, 4.0)];
    for (i, (freq, gain)) in BANDS.iter().enumerate() {
        let w = std::f32::consts::TAU * freq / rate as f32;
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for (k, s) in x.iter().enumerate() {
            let win = 0.5 - 0.5 * (std::f32::consts::TAU * k as f32 / n).cos();
            re += s * win * (w * k as f32).cos();
            im += s * win * (w * k as f32).sin();
        }
        let mag = (re * re + im * im).sqrt() * 4.0 / n * gain;
        let db = 20.0 * mag.max(1e-6).log10();
        let v = ((db + 58.0) / 38.0).clamp(0.0, 1.0);
        let mid = BARS / 2;
        out[mid + i] = v;
        out[mid - i] = v;
    }
    out
}

/// Windowed-sinc resampler to 16 kHz.
pub fn resample(x: &[f32], from: u32) -> Vec<f32> {
    if from == RATE || x.is_empty() {
        return x.to_vec();
    }
    let ratio = from as f64 / RATE as f64;
    let cutoff = (1.0 / ratio).min(1.0) * 0.92;
    let half = (16.0 / cutoff).ceil() as i64;
    let len = (x.len() as f64 / ratio) as usize;
    let phases = 256usize;
    // Precomputed filter table; the nearest of 256 phases is well below the noise of any microphone.
    let table: Vec<Vec<f32>> = (0..=phases)
        .map(|p| {
            let frac = p as f64 / phases as f64;
            let mut t: Vec<f64> = (-half + 1..=half)
                .map(|k| {
                    let d = k as f64 - frac;
                    let s = if d.abs() < 1e-9 { cutoff } else { (std::f64::consts::PI * d * cutoff).sin() / (std::f64::consts::PI * d) };
                    s * (0.5 + 0.5 * (std::f64::consts::PI * d / (half as f64 + 1.0)).cos())
                })
                .collect();
            let sum: f64 = t.iter().sum();
            t.iter_mut().for_each(|v| *v /= sum);
            t.into_iter().map(|v| v as f32).collect()
        })
        .collect();
    (0..len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let base = pos.floor() as i64;
            let f = &table[((pos - base as f64) * phases as f64).round() as usize];
            f.iter()
                .enumerate()
                .map(|(j, c)| {
                    let k = base - half + 1 + j as i64;
                    if k >= 0 && (k as usize) < x.len() { c * x[k as usize] } else { 0.0 }
                })
                .sum()
        })
        .collect()
}

pub fn to_wav(pcm: &[f32]) -> Vec<u8> {
    let bytes = pcm.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + bytes as usize);
    w.extend(b"RIFF");
    w.extend((36 + bytes).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(1u16.to_le_bytes());
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 2).to_le_bytes());
    w.extend(2u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend(bytes.to_le_bytes());
    for s in pcm {
        w.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    w
}

/// Reads 16-bit PCM WAV files (used by the command line and tests).
pub fn read_wav(b: &[u8]) -> Result<Vec<f32>, String> {
    if b.len() < 12 || &b[..4] != b"RIFF" {
        return Err("keine WAV-Datei".into());
    }
    let (mut pos, mut ch, mut rate, mut bits) = (12, 1usize, RATE, 16);
    while pos + 8 <= b.len() {
        let len = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &b[pos + 8..(pos + 8 + len).min(b.len())];
        match &b[pos..pos + 4] {
            b"fmt " if body.len() >= 16 => {
                ch = (u16::from_le_bytes([body[2], body[3]]) as usize).max(1);
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
                bits = u16::from_le_bytes([body[14], body[15]]);
            }
            b"data" => {
                if bits != 16 {
                    return Err("nur 16-Bit-WAV wird unterstützt".into());
                }
                let mono: Vec<f32> = body
                    .chunks_exact(2 * ch)
                    .map(|f| f.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).sum::<f32>() / ch as f32)
                    .collect();
                return Ok(resample(&mono, rate));
            }
            _ => {}
        }
        pos += 8 + len + (len & 1);
    }
    Err("WAV ohne Audiodaten".into())
}

/// Loudest 50 ms window; tells real speech from an open but silent microphone.
pub fn peak_rms(pcm: &[f32]) -> f32 {
    pcm.chunks(RATE as usize / 20)
        .map(|c| (c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32).sqrt())
        .fold(0.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(f: f32, rate: u32, n: usize) -> Vec<f32> {
        (0..n).map(|i| (std::f32::consts::TAU * f * i as f32 / rate as f32).sin() * 0.5).collect()
    }

    #[test]
    fn resampling_keeps_speech_and_removes_aliases() {
        let y = resample(&tone(440.0, 48_000, 48_000), 48_000);
        assert_eq!(y.len(), 16_000);
        let want = tone(440.0, RATE, 16_000);
        let err = (500..15_500).map(|i| (y[i] - want[i]).abs()).fold(0.0, f32::max);
        assert!(err < 0.01, "error {err}");
        let alias = resample(&tone(12_000.0, 48_000, 48_000), 48_000);
        assert!(peak_rms(&alias[1000..15_000]) < 0.003);
        let y = resample(&tone(440.0, 44_100, 44_100), 44_100);
        assert!((500..15_500).all(|i| (y[i] - want[i]).abs() < 0.01));
    }

    #[test]
    fn wav_roundtrip() {
        let x = tone(300.0, RATE, 1600);
        let y = read_wav(&to_wav(&x)).unwrap();
        assert!(x.iter().zip(&y).all(|(a, b)| (a - b).abs() < 1e-3) && x.len() == y.len());
        assert!(read_wav(b"nope").is_err());
    }

    #[test]
    fn bars_react_to_sound() {
        assert_eq!(spectrum(&vec![0.0; 1500], 48_000), [0.0; BARS]);
        assert!(spectrum(&tone(200.0, 48_000, 1500), 48_000)[BARS / 2] > 0.6);
    }
}
