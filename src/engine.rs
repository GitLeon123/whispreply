//! Safe wrapper around native/engine.cpp.
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

extern "C" {
    fn wf_init(log: extern "C" fn(*const c_char));
    fn wf_str_free(p: *mut c_char);
    fn wf_gpu_name() -> *mut c_char;
    fn wf_whisper_load(path: *const c_char, gpu: bool) -> *mut c_void;
    fn wf_whisper_free(w: *mut c_void);
    fn wf_whisper_run(w: *mut c_void, pcm: *const f32, n: c_int, lang: *const c_char, prompt: *const c_char, vad: *const c_char) -> *mut c_char;
    fn wf_llm_load(path: *const c_char, gpu: bool) -> *mut c_void;
    fn wf_llm_free(l: *mut c_void);
    fn wf_llm_run(l: *mut c_void, prompt: *const c_char, max_tokens: c_int) -> *mut c_char;
}

extern "C" fn on_log(p: *const c_char) {
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy();
    crate::log(s.trim_end());
}

fn take(p: *mut c_char) -> Option<String> {
    if p.is_null() {
        return None;
    }
    let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
    unsafe { wf_str_free(p) };
    Some(s)
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}

fn c_path(p: &Path) -> CString {
    // The manifest sets the process code page to UTF-8, so this also works for non-ASCII profiles.
    c(&p.to_string_lossy())
}

/// GPU name if one is usable. Initialises the backends on first use.
pub fn gpu_name() -> Option<String> {
    static GPU: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    GPU.get_or_init(|| unsafe {
        wf_init(on_log);
        take(wf_gpu_name())
    })
    .clone()
}

pub struct Whisper(*mut c_void);
unsafe impl Send for Whisper {}

impl Whisper {
    pub fn load(path: &Path, gpu: bool) -> Option<Self> {
        let gpu = gpu_name().is_some() && gpu;
        let p = unsafe { wf_whisper_load(c_path(path).as_ptr(), gpu) };
        (!p.is_null()).then_some(Self(p))
    }

    /// `pcm` is 16 kHz mono.
    pub fn run(&mut self, pcm: &[f32], lang: &str, prompt: &str, vad: &Path) -> Option<String> {
        let (l, p, v) = (c(lang), c(prompt), c_path(vad));
        take(unsafe { wf_whisper_run(self.0, pcm.as_ptr(), pcm.len() as c_int, l.as_ptr(), p.as_ptr(), v.as_ptr()) })
    }
}

impl Drop for Whisper {
    fn drop(&mut self) {
        unsafe { wf_whisper_free(self.0) }
    }
}

pub struct Llm(*mut c_void);
unsafe impl Send for Llm {}

impl Llm {
    pub fn load(path: &Path, gpu: bool) -> Option<Self> {
        let gpu = gpu_name().is_some() && gpu;
        let p = unsafe { wf_llm_load(c_path(path).as_ptr(), gpu) };
        (!p.is_null()).then_some(Self(p))
    }

    pub fn run(&mut self, prompt: &str, max_tokens: usize) -> Option<String> {
        take(unsafe { wf_llm_run(self.0, c(prompt).as_ptr(), max_tokens as c_int) })
    }
}

impl Drop for Llm {
    fn drop(&mut self) {
        unsafe { wf_llm_free(self.0) }
    }
}
