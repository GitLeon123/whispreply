//! Background thread that owns the models and turns audio into finished text.
use crate::cleanup::{self, AppKind};
use crate::engine::{Llm, Whisper};
use crate::settings::{Cleanup, Device, Engine, Settings};
use crate::{audio, mistral, models, prompts};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Models are dropped after this time without a dictation to free GPU memory.
/// They reload while the next dictation is still being spoken.
const UNLOAD_AFTER: Duration = Duration::from_secs(10 * 60);

pub struct Request {
    pub id: u64,
    pub pcm: Vec<f32>,
    pub settings: Settings,
    pub key: String,
    pub app: String,
    pub title: String,
}

pub enum Job {
    /// Recording started: get the models ready.
    Prepare(Settings),
    Run(Box<Request>),
}

pub struct Output {
    pub raw: String,
    pub text: String,
    /// Something worked only partially, e.g. Mistral was offline.
    pub note: Option<String>,
}

pub struct Reply {
    pub id: u64,
    pub app: String,
    pub seconds: f32,
    /// `Ok(None)` = no speech in the recording.
    pub result: Result<Option<Output>, String>,
}

pub fn start(reply: impl Fn(Reply) + Send + 'static) -> Sender<Job> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("worker".into())
        .stack_size(8 << 20)
        .spawn(move || run(rx, reply))
        .unwrap();
    tx
}

#[derive(Default)]
pub struct Models {
    whisper: Option<((String, bool), Whisper)>,
    llm: Option<(bool, Llm)>,
}

impl Models {
    fn prepare(&mut self, s: &Settings) {
        if s.engine == Engine::Local {
            let _ = self.whisper(s);
            if wants_llm(s) {
                self.llm(s);
            }
        }
    }

    fn whisper(&mut self, s: &Settings) -> Result<&mut Whisper, String> {
        let want = (s.speech_model.clone(), s.device == Device::Auto);
        if self.whisper.as_ref().is_none_or(|w| w.0 != want) {
            self.whisper = None; // free the old model first
            let path = models::path(&s.speech_model);
            if !path.is_file() {
                return Err("Kein Sprachmodell installiert".into());
            }
            let t = Instant::now();
            let w = Whisper::load(&path, want.1)
                .or_else(|| {
                    crate::log("speech model did not load on the GPU, using the CPU");
                    Whisper::load(&path, false)
                })
                .ok_or("Sprachmodell konnte nicht geladen werden")?;
            crate::log(&format!("speech model loaded in {} ms", t.elapsed().as_millis()));
            self.whisper = Some((want, w));
        }
        Ok(&mut self.whisper.as_mut().unwrap().1)
    }

    fn llm(&mut self, s: &Settings) -> Option<&mut Llm> {
        let gpu = s.device == Device::Auto;
        if self.llm.as_ref().is_none_or(|l| l.0 != gpu) {
            self.llm = None;
            let path = models::path(models::TEXT.file);
            if !path.is_file() {
                return None;
            }
            let t = Instant::now();
            let mut l = Llm::load(&path, gpu)?;
            // Evaluates the instructions once so the first dictation is as fast as the rest.
            let warm = cleanup::mistral_prompt(&cleanup::messages("ok", s, s.tone_other));
            let _ = l.run(&warm, 1);
            crate::log(&format!("text model loaded in {} ms", t.elapsed().as_millis()));
            self.llm = Some((gpu, l));
        }
        self.llm.as_mut().map(|l| &mut l.1)
    }

    pub fn process(&mut self, r: &Request) -> Result<Option<Output>, String> {
        let s = &r.settings;
        if audio::peak_rms(&r.pcm) < 0.0012 {
            return Ok(None);
        }
        let mut note = None;
        let t = Instant::now();
        let raw = match s.engine {
            Engine::Local => self.local_speech(s, &r.pcm)?,
            Engine::Mistral => {
                match mistral::transcribe(&r.key, &s.mistral_speech_model, &audio::to_wav(&r.pcm), &s.language, &s.dictionary) {
                    Ok(t) => t,
                    Err(e) if models::installed(&s.speech_model) => {
                        note = Some(format!("{e} – lokal erkannt"));
                        self.local_speech(s, &r.pcm)?
                    }
                    Err(e) => return Err(e),
                }
            }
        };
        let speech_ms = t.elapsed().as_millis();
        let raw = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        if cleanup::is_hallucination(&raw) {
            return Ok(None);
        }
        if let Some(text) = cleanup::exact_snippet(&raw, &s.snippets) {
            return Ok(Some(Output { raw, text, note }));
        }

        let t = Instant::now();
        let kind = cleanup::app_kind(&r.app, &r.title, &s.prompt_apps);
        let offline = note.is_some();
        let prompt = if kind == AppKind::Prompt && prompts::wanted(&raw, s) { self.prompt(&raw, r, offline) } else { None };
        let text = match prompt {
            Some(p) => p,
            None if s.cleanup == Cleanup::Off => raw.clone(),
            None => self.clean(&raw, r, kind, offline),
        };
        crate::log(&format!("{:.1} s audio: speech {speech_ms} ms, clean-up {} ms", r.pcm.len() as f32 / 16000.0, t.elapsed().as_millis()));
        let text = cleanup::expand_snippets(&text, &s.snippets);
        Ok(Some(Output { raw, text, note }))
    }

    fn local_speech(&mut self, s: &Settings, pcm: &[f32]) -> Result<String, String> {
        let prompt = s.dictionary.join(", ");
        self.whisper(s)?.run(pcm, &s.language, &prompt, &models::vad_path()).ok_or_else(|| {
            self.whisper = None;
            "Spracherkennung fehlgeschlagen".into()
        })
    }

    /// Rewrites the dictation into a prompt, `None` if the result is not trustworthy.
    fn prompt(&mut self, raw: &str, r: &Request, offline: bool) -> Option<String> {
        let s = &r.settings;
        for level in prompts::attempts(s.prompt_level) {
            let out = self.ask(&prompts::messages(raw, s, level), raw.len() / 2 + 160, r, offline, true);
            if let Some(ok) = out.and_then(|o| prompts::accept(raw, &o, level)) {
                return Some(ok);
            }
            crate::log(&format!("prompt at level {level:?} rejected"));
        }
        None
    }

    /// Mistral if selected and reachable, otherwise the local text model.
    fn ask(&mut self, msgs: &[cleanup::Message], budget: usize, r: &Request, offline: bool, local: bool) -> Option<String> {
        let s = &r.settings;
        if s.engine == Engine::Mistral && !offline {
            match mistral::chat(&r.key, &s.mistral_text_model, msgs, budget) {
                Ok(out) => return Some(out),
                Err(e) => crate::log(&format!("clean-up without Mistral: {e}")),
            }
        }
        local.then(|| self.llm(s))??.run(&cleanup::mistral_prompt(msgs), budget)
    }

    /// `offline`: Mistral already failed for the speech, do not wait for it again.
    fn clean(&mut self, raw: &str, r: &Request, kind: AppKind, offline: bool) -> String {
        let s = &r.settings;
        let tone = cleanup::tone_for(s, kind);
        // One or two words leave nothing to correct.
        if raw.split_whitespace().count() > 2 {
            let msgs = cleanup::messages(raw, s, tone);
            let budget = raw.len() / 2 + 64;
            let out = self.ask(&msgs, budget, r, offline, wants_llm(s));
            if let Some(out) = out {
                if let Some(ok) = cleanup::accept(raw, &out, s.cleanup) {
                    return cleanup::apply_tone(ok, tone);
                }
                crate::log("clean-up rejected, keeping the transcript");
            }
        }
        cleanup::basic(raw, tone)
    }
}

/// On the CPU the light level stays rule-based, a language model would take too long for it.
fn wants_llm(s: &Settings) -> bool {
    match s.cleanup {
        Cleanup::Off => false,
        Cleanup::Light => s.device == Device::Auto && crate::engine::gpu_name().is_some(),
        _ => true,
    }
}

fn run(rx: Receiver<Job>, reply: impl Fn(Reply)) {
    let mut m = Models::default();
    loop {
        match rx.recv_timeout(UNLOAD_AFTER) {
            Ok(Job::Prepare(s)) => m.prepare(&s),
            Ok(Job::Run(r)) => {
                let result = m.process(&r);
                reply(Reply { id: r.id, app: r.app, seconds: r.pcm.len() as f32 / audio::RATE as f32, result });
            }
            Err(RecvTimeoutError::Timeout) => m = Models::default(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
