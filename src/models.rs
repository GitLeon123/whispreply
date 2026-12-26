//! Catalogue and downloader for the local models.
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Model {
    pub file: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

const WHISPER: &str = "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/";

pub const SPEECH: [Model; 4] = [
    Model { file: "ggml-large-v3-turbo-q5_0.bin", name: "Whisper Large v3 Turbo", note: "Empfohlen · schnell und sehr genau", url: WHISPER, size: 574_041_195, sha256: "394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2" },
    Model { file: "ggml-large-v3-q5_0.bin", name: "Whisper Large v3", note: "Höchste Genauigkeit · braucht eine GPU", url: WHISPER, size: 1_081_140_203, sha256: "d75795ecff3f83b5faa89d1900604ad8c780abd5739fae406de19f23ecd98ad1" },
    Model { file: "ggml-small-q5_1.bin", name: "Whisper Small", note: "Für schwächere PCs und reine CPU", url: WHISPER, size: 190_085_487, sha256: "ae85e4a935d7a567bd102fe55afc16bb595bdb618e11b2fc7591bc08120411bb" },
    Model { file: "ggml-base-q5_1.bin", name: "Whisper Base", note: "Am schnellsten · ungenauer", url: WHISPER, size: 59_707_625, sha256: "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898" },
];

pub const TEXT: Model = Model {
    file: "Ministral-3-3B-Instruct-2512-Q4_K_M.gguf",
    name: "Ministral 3 3B",
    note: "Korrigiert Versprecher, Grammatik und Stil lokal",
    url: "https://huggingface.co/mistralai/Ministral-3-3B-Instruct-2512-GGUF/resolve/main/",
    size: 2_147_023_008,
    sha256: "9ed150d4367e68df0ac8e1540f6ddc65b42d0ee26378329d1ecbca60f93fc5f8",
};

const VAD: &[u8] = include_bytes!("../assets/ggml-silero-v6.2.0.bin");

pub fn find(file: &str) -> Option<&'static Model> {
    SPEECH.iter().chain([&TEXT]).find(|m| m.file == file)
}

pub fn path(file: &str) -> PathBuf {
    crate::settings::models_dir().join(file)
}

pub fn installed(file: &str) -> bool {
    path(file).is_file()
}

/// The voice activity model is tiny and ships inside the .exe.
pub fn vad_path() -> PathBuf {
    let p = path("ggml-silero-v6.2.0.bin");
    if fs::metadata(&p).map(|m| m.len()).ok() != Some(VAD.len() as u64) {
        let _ = crate::settings::write_atomic(&p, VAD);
    }
    p
}

/// Resumes partial downloads and verifies the checksum before the file becomes visible.
pub fn download(m: &Model, cancel: &AtomicBool, mut progress: impl FnMut(f32)) -> Result<(), String> {
    let target = path(m.file);
    let part = target.with_extension("part");
    let io = |e: std::io::Error| match e.raw_os_error() {
        Some(112) => "Nicht genug Speicherplatz".to_string(),
        _ => format!("Schreibfehler: {e}"),
    };
    let mut hash = Sha256::new();
    let mut have = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    if let Ok(mut f) = File::open(&part) {
        loop {
            let n = f.read(&mut buf).map_err(io)?;
            if n == 0 { break }
            hash.update(&buf[..n]);
            have += n as u64;
        }
    }
    if have > m.size {
        let _ = fs::remove_file(&part);
        have = 0;
        hash = Sha256::new();
    }
    if have < m.size {
        let mut req = crate::mistral::agent(None).get(format!("{}{}", m.url, m.file));
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut res = req.call().map_err(|e| {
            crate::log(&format!("download: {e}"));
            "Download nicht möglich – Internetverbindung prüfen".to_string()
        })?;
        match res.status().as_u16() {
            206 => {}
            200 => {
                have = 0;
                hash = Sha256::new();
            }
            s => return Err(format!("Download-Fehler {s}")),
        }
        let mut out = OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(&part).map_err(io)?;
        let mut body = res.body_mut().as_reader();
        let mut last = std::time::Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            let n = body.read(&mut buf).map_err(|_| "Verbindung unterbrochen – erneut starten setzt fort".to_string())?;
            if n == 0 { break }
            out.write_all(&buf[..n]).map_err(io)?;
            hash.update(&buf[..n]);
            have += n as u64;
            if last.elapsed().as_millis() > 100 {
                last = std::time::Instant::now();
                progress(have as f32 / m.size as f32);
            }
        }
        out.flush().map_err(io)?;
    }
    let hex: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if hex != m.sha256 {
        if have >= m.size {
            let _ = fs::remove_file(&part);
        }
        return Err("Download unvollständig – bitte erneut versuchen".into());
    }
    fs::rename(&part, &target).map_err(io)
}
