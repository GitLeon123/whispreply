use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Security::Credentials::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    Local,
    Mistral,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Device {
    Auto,
    Cpu,
}

/// How much the dictation may be rewritten.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cleanup {
    Off,
    Light,
    Medium,
    Strong,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Formal,
    Casual,
    VeryCasual,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn is_dark(self) -> bool {
        use windows::Win32::System::Registry::*;
        match self {
            Theme::Light => false,
            Theme::Dark => true,
            Theme::System => unsafe {
                let (mut light, mut len) = (1u32, 4u32);
                let _ = RegGetValueW(
                    HKEY_CURRENT_USER,
                    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                    w!("AppsUseLightTheme"),
                    RRF_RT_REG_DWORD,
                    None,
                    Some(&mut light as *mut u32 as *mut _),
                    Some(&mut len),
                );
                light == 0
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub engine: Engine,
    pub device: Device,
    pub speech_model: String,
    pub cleanup: Cleanup,
    pub tone_chat: Tone,
    pub tone_mail: Tone,
    pub tone_other: Tone,
    /// How far dictations in AI tools are rewritten into prompts.
    pub prompt_level: Cleanup,
    /// Program or window names of these tools, separated by commas.
    pub prompt_apps: String,
    /// Whisper language code, empty = detect.
    pub language: String,
    /// Input device name, empty = system default.
    pub microphone: String,
    /// Virtual key codes that have to be held together.
    pub hotkey: Vec<u16>,
    pub theme: Theme,
    pub sounds: bool,
    pub show_idle_bar: bool,
    pub autostart: bool,
    pub dictionary: Vec<String>,
    pub snippets: Vec<Snippet>,
    pub mistral_speech_model: String,
    pub mistral_text_model: String,
    /// Keeps settings written by a newer version intact.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            engine: Engine::Local,
            device: Device::Auto,
            speech_model: "ggml-large-v3-turbo-q5_0.bin".into(),
            cleanup: Cleanup::Medium,
            tone_chat: Tone::Casual,
            tone_mail: Tone::Formal,
            tone_other: Tone::Formal,
            prompt_level: Cleanup::Light,
            prompt_apps: crate::prompts::DEFAULT_APPS.into(),
            language: String::new(),
            microphone: String::new(),
            hotkey: vec![0x11, 0x5B], // Ctrl + Win
            theme: Theme::System,
            sounds: true,
            show_idle_bar: false,
            autostart: false,
            dictionary: vec![],
            snippets: vec![],
            mistral_speech_model: crate::mistral::SPEECH[0].id.into(),
            mistral_text_model: crate::mistral::TEXT[0].id.into(),
            other: BTreeMap::new(),
        }
    }
}

/// `portable.txt` next to the exe keeps everything in a folder beside it.
fn portable() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join("portable.txt").is_file().then(|| dir.join("Daten"))
}

fn env_dir(var: &str) -> PathBuf {
    let home = std::env::var_os("WHISPREPLY_HOME").map(PathBuf::from).map(|h| h.join("Whispreply"));
    let dir = home.or_else(portable).unwrap_or_else(|| PathBuf::from(std::env::var_os(var).unwrap_or_default()).join("Whispreply"));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn config_dir() -> PathBuf {
    env_dir("APPDATA")
}

/// Models are large, so they live in the non-roaming profile.
pub fn models_dir() -> PathBuf {
    let dir = portable().unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Whispreply")).join("models");
    let _ = fs::create_dir_all(&dir);
    dir
}

/// Write to a temporary file first so a crash never leaves a half-written file.
pub fn write_atomic(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, data)?;
    fs::rename(&tmp, path)
}

impl Settings {
    pub fn load() -> Self {
        let path = config_dir().join("settings.json");
        let Ok(text) = fs::read_to_string(&path) else { return Self::default() };
        let mut s: Self = serde_json::from_str(&text).unwrap_or_else(|e| {
            crate::log(&format!("settings.json unreadable, starting with defaults: {e}"));
            let _ = fs::copy(&path, path.with_extension("broken.json"));
            Self::default()
        });
        s.upgrade();
        s
    }

    /// Default up to version 1.1, Mistral switches it off on 30 April 2027.
    fn upgrade(&mut self) {
        if self.mistral_speech_model == "voxtral-mini-latest" {
            self.mistral_speech_model = Self::default().mistral_speech_model;
        }
    }

    pub fn save(&self) {
        let json = serde_json::to_vec_pretty(self).unwrap();
        if let Err(e) = write_atomic(&config_dir().join("settings.json"), &json) {
            crate::log(&format!("saving settings failed: {e}"));
        }
    }
}

// ---- API key: Windows Credential Manager, never in settings.json ----------

const CRED: PCWSTR = w!("Whispreply/MistralApiKey");

pub fn load_api_key() -> String {
    if let Ok(k) = std::env::var("WHISPREPLY_MISTRAL_KEY") {
        return k;
    }
    unsafe {
        let mut p = std::ptr::null_mut();
        if CredReadW(CRED, CRED_TYPE_GENERIC, None, &mut p).is_err() {
            return String::new();
        }
        let c = &*p;
        let blob = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize);
        let key = String::from_utf8_lossy(blob).into_owned();
        CredFree(p as *const _);
        key
    }
}

pub fn save_api_key(key: &str) -> windows::core::Result<()> {
    unsafe {
        if key.is_empty() {
            let _ = CredDeleteW(CRED, CRED_TYPE_GENERIC, None);
            return Ok(());
        }
        let mut blob = key.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(CRED.0 as *mut _),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        CredWriteW(&cred, 0)
    }
}

pub fn set_autostart(on: bool) {
    use windows::Win32::System::Registry::*;
    const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let cmd: Vec<u16> = format!("\"{}\" --hidden", exe.display()).encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Whispreply"), REG_SZ.0, Some(cmd.as_ptr() as _), (cmd.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Whispreply"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_speech_model_is_replaced() {
        let load = |id: &str| {
            let mut s: Settings = serde_json::from_str(&format!(r#"{{"mistral_speech_model":"{id}"}}"#)).unwrap();
            s.upgrade();
            s.mistral_speech_model
        };
        assert_eq!(load("voxtral-mini-latest"), "voxtral-mini-transcribe-3-1");
        assert_eq!(load("voxtral-small-transcribe-3-1"), "voxtral-small-transcribe-3-1");
        assert_eq!(load("something-else"), "something-else");
    }
}
