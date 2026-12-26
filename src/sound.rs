//! Short synthesised start/stop chimes.
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::*;

fn chime(notes: &[(f32, f32)]) -> Vec<u8> {
    let rate = crate::audio::RATE as f32;
    let len = (rate * 0.32) as usize;
    let pcm: Vec<f32> = (0..len)
        .map(|i| {
            let t = i as f32 / rate;
            notes
                .iter()
                .filter(|(_, at)| t >= *at)
                .map(|(f, at)| {
                    let t = t - at;
                    let env = (t * 250.0).min(1.0) * (-t * 22.0).exp();
                    let w = std::f32::consts::TAU * f * t;
                    (w.sin() + 0.18 * (2.0 * w).sin()) * env * 0.11
                })
                .sum::<f32>()
                * (1.0 - i as f32 / len as f32)
        })
        .collect();
    crate::audio::to_wav(&pcm)
}

fn play(wav: &'static [u8]) {
    unsafe {
        let _ = PlaySoundW(PCWSTR(wav.as_ptr() as *const u16), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
    }
}

pub fn start() {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    play(W.get_or_init(|| chime(&[(659.3, 0.0), (987.8, 0.06)])));
}

pub fn stop() {
    static W: OnceLock<Vec<u8>> = OnceLock::new();
    play(W.get_or_init(|| chime(&[(783.99, 0.0), (587.3, 0.06)])));
}
