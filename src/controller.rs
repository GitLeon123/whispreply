//! Ties hotkey, microphone, worker, overlay and window together.
use crate::audio::Recorder;
use crate::history::{Entry, History};
use crate::hotkey::{self, Key};
use crate::overlay::{Click, Cmd, Overlay};
use crate::cleanup::{self, AppKind};
use crate::settings::{Cleanup, Engine, Settings};
use crate::worker::{Job, Reply, Request};
use crate::{insert, models, sound};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Event {
    Key(Key),
    Click(Click),
    Reply(Reply),
}

pub struct Shared {
    pub settings: Settings,
    pub key: String,
    pub history: History,
}

impl Shared {
    /// The selected engine has everything it needs.
    pub fn ready(&self) -> bool {
        match self.settings.engine {
            Engine::Local => models::installed(&self.settings.speech_model),
            Engine::Mistral => !self.key.is_empty(),
        }
    }
}

/// What the controller needs from the main window.
pub struct Ui {
    pub history_changed: Box<dyn Fn() + Send>,
    pub show_setup: Box<dyn Fn() + Send>,
    pub hotkey_captured: Box<dyn Fn(Vec<u16>) + Send>,
}

/// Shorter presses are taps, not dictations.
const TAP: Duration = Duration::from_millis(300);
const DOUBLE_TAP: Duration = Duration::from_millis(450);
const MAX_SECONDS: f32 = 20.0 * 60.0;

struct Recording {
    rec: Recorder,
    started: Instant,
    locked: bool,
    prompt: bool,
    app: String,
    title: String,
}

pub struct Controller {
    pub shared: Arc<Mutex<Shared>>,
    pub overlay: Overlay,
    pub worker: Sender<Job>,
    pub ui: Ui,
    recording: Option<Recording>,
    last_tap: Option<Instant>,
    next_id: u64,
    /// Dictations up to this id were cancelled.
    cancelled: u64,
    running: u32,
    /// Finished while the user was already speaking again.
    waiting: Vec<Reply>,
    last_insert: Option<(isize, Instant)>,
}

impl Controller {
    pub fn new(shared: Arc<Mutex<Shared>>, overlay: Overlay, worker: Sender<Job>, ui: Ui) -> Self {
        Self { shared, overlay, worker, ui, recording: None, last_tap: None, next_id: 1, cancelled: 0, running: 0, waiting: vec![], last_insert: None }
    }

    pub fn run(mut self, rx: Receiver<Event>) {
        loop {
            match rx.recv_timeout(Duration::from_millis(250)) {
                Ok(Event::Key(k)) => self.on_key(k),
                Ok(Event::Click(Click::Start)) => self.begin(true),
                Ok(Event::Click(Click::Stop)) => self.finish(),
                Ok(Event::Click(Click::Cancel)) => self.cancel(),
                Ok(Event::Reply(r)) if self.recording.is_some() => self.waiting.push(r),
                Ok(Event::Reply(r)) => self.on_reply(r),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if let Some(r) = &self.recording {
                let m = r.rec.meter();
                if m.failed() {
                    self.finish();
                    self.notice("Das Mikrofon wurde getrennt");
                } else if m.seconds() > MAX_SECONDS {
                    self.finish();
                }
            } else {
                for r in std::mem::take(&mut self.waiting) {
                    self.on_reply(r);
                }
            }
            hotkey::RECORDING.store(self.recording.is_some() || self.running > 0, Ordering::Relaxed);
        }
    }

    fn notice(&self, t: &str) {
        self.overlay.send(Cmd::Notice(t.into()));
    }

    fn on_key(&mut self, k: Key) {
        match k {
            Key::Down => match &self.recording {
                Some(r) if r.locked => self.finish(),
                Some(_) => {}
                None => {
                    let double = self.last_tap.take().is_some_and(|t| t.elapsed() < DOUBLE_TAP);
                    self.begin(double);
                }
            },
            Key::Up => {
                let Some(r) = self.recording.as_ref().filter(|r| !r.locked) else { return };
                if r.started.elapsed() < TAP {
                    self.last_tap = Some(Instant::now());
                    self.discard();
                } else {
                    self.finish();
                }
            }
            Key::Lock => {
                if let Some(r) = &mut self.recording {
                    r.locked = true;
                    self.overlay.send(Cmd::Listening { meter: r.rec.meter(), locked: true, prompt: r.prompt });
                }
            }
            Key::Interrupted => {
                // Right at the start it was just another shortcut, later the speech is worth keeping.
                match &self.recording {
                    Some(r) if r.locked => {}
                    Some(r) if r.started.elapsed() < Duration::from_millis(1200) => self.discard(),
                    Some(_) => self.finish(),
                    None => {}
                }
            }
            Key::Escape => self.cancel(),
            Key::PasteLast => {
                let last = self.shared.lock().unwrap().history.entries.last().map(|e| e.text.clone());
                match last {
                    Some(t) => self.paste(&t),
                    None => self.notice("Noch kein Diktat vorhanden"),
                }
            }
            Key::Captured(keys) => (self.ui.hotkey_captured)(keys),
        }
    }

    fn begin(&mut self, locked: bool) {
        if self.recording.is_some() {
            return;
        }
        let (settings, ready) = {
            let s = self.shared.lock().unwrap();
            (s.settings.clone(), s.ready())
        };
        if !ready {
            self.notice(if settings.engine == Engine::Local { "Zuerst ein Sprachmodell laden" } else { "Zuerst den Mistral-API-Key eintragen" });
            (self.ui.show_setup)();
            return;
        }
        let (_, app, title) = insert::foreground();
        match Recorder::start(&settings.microphone) {
            Ok(rec) => {
                if settings.sounds {
                    sound::start();
                }
                let prompt = settings.prompt_level != Cleanup::Off && cleanup::app_kind(&app, &title, &settings.prompt_apps) == AppKind::Prompt;
                self.overlay.send(Cmd::Listening { meter: rec.meter(), locked, prompt });
                self.recording = Some(Recording { rec, started: Instant::now(), locked, prompt, app, title });
                let _ = self.worker.send(Job::Prepare(settings));
            }
            Err(e) => {
                crate::log(&e);
                self.notice(&e);
            }
        }
    }

    /// Back to the state without a recording.
    fn rest(&self) {
        self.overlay.send(if self.running > 0 { Cmd::Working } else { Cmd::Idle });
    }

    fn discard(&mut self) {
        self.recording = None;
        self.rest();
    }

    fn cancel(&mut self) {
        if self.recording.is_some() {
            self.discard();
            self.notice("Diktat abgebrochen");
        } else if self.running > 0 {
            self.cancelled = self.next_id - 1;
            self.overlay.send(Cmd::Idle);
            self.notice("Diktat abgebrochen");
        }
    }

    fn finish(&mut self) {
        let Some(r) = self.recording.take() else { return };
        let (settings, key) = {
            let s = self.shared.lock().unwrap();
            (s.settings.clone(), s.key.clone())
        };
        if settings.sounds {
            sound::stop();
        }
        let id = self.next_id;
        self.next_id += 1;
        self.running += 1;
        self.overlay.send(Cmd::Working);
        let req = Request { id, pcm: r.rec.finish(), settings, key, app: r.app, title: r.title };
        let _ = self.worker.send(Job::Run(Box::new(req)));
    }

    fn on_reply(&mut self, r: Reply) {
        self.running = self.running.saturating_sub(1);
        self.rest();
        if r.id <= self.cancelled {
            return;
        }
        match r.result {
            Err(e) => self.notice(&e),
            Ok(None) => self.notice("Nichts verstanden – stimmt das Mikrofon?"),
            Ok(Some(o)) => {
                // Save first: the text is in the history even if inserting fails.
                self.shared.lock().unwrap().history.add(Entry {
                    time: chrono::Utc::now().timestamp(),
                    text: o.text.clone(),
                    raw: o.raw,
                    app: r.app,
                    seconds: r.seconds,
                });
                (self.ui.history_changed)();
                self.paste(&o.text);
                if let Some(n) = o.note {
                    self.notice(&n);
                }
            }
        }
    }

    fn paste(&mut self, text: &str) {
        let (hwnd, ..) = insert::foreground();
        // Continue the previous dictation in the same field with a space.
        let typed = hotkey::TYPED.swap(false, Ordering::Relaxed);
        let follow_up = !typed && self.last_insert.is_some_and(|(h, t)| h == hwnd && t.elapsed() < Duration::from_secs(120));
        let text = if follow_up { format!(" {text}") } else { text.to_string() };
        match insert::paste(&text) {
            Ok(()) => self.last_insert = Some((hwnd, Instant::now())),
            Err(e) => self.notice(&e),
        }
    }
}
