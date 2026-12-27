//! Main window, tray icon and everything that connects them to the settings.
use crate::controller::{Controller, Event, Shared, Ui};
use crate::hotkey::{self, chord_name, chord_ok};
use crate::overlay::{self, Cmd, Overlay};
use crate::settings::*;
use crate::stats::{self, Stats};
use crate::{audio, engine, mistral, models, worker};
use slint::{ComponentHandle, Model as _, ModelRc, SharedString, VecModel, Weak};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

slint::include_modules!();

const LANGUAGES: [(&str, &str); 16] = [
    ("", "Automatisch erkennen"), ("de", "Deutsch"), ("en", "Englisch"), ("fr", "Französisch"), ("it", "Italienisch"),
    ("es", "Spanisch"), ("pt", "Portugiesisch"), ("nl", "Niederländisch"), ("pl", "Polnisch"), ("cs", "Tschechisch"),
    ("hu", "Ungarisch"), ("hr", "Kroatisch"), ("tr", "Türkisch"), ("ru", "Russisch"), ("uk", "Ukrainisch"), ("ja", "Japanisch"),
];
const DEFAULT_MIC: &str = "Standardmikrofon";

type Downloads = Arc<Mutex<HashMap<&'static str, DownloadState>>>;

#[derive(Default)]
struct DownloadState {
    progress: f32,
    running: bool,
    error: String,
    cancel: Arc<AtomicBool>,
}

#[derive(Clone)]
struct Ctx {
    app: Weak<App>,
    shared: Arc<Mutex<Shared>>,
    overlay: Overlay,
    downloads: Downloads,
    worker: std::sync::mpsc::Sender<worker::Job>,
}

fn list(v: impl IntoIterator<Item = SharedString>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from_iter(v))
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn duration_text(seconds: f64) -> String {
    let s = seconds.round() as u64;
    match s {
        0 if seconds > 0.0 => "< 1 Sek.".into(),
        0..60 => format!("{s} Sek."),
        60..3600 if s % 60 == 0 => format!("{} Min.", s / 60),
        60..3600 => format!("{} Min. {} Sek.", s / 60, s % 60),
        _ => {
            let minutes = (seconds / 60.0).round() as u64;
            let hours = thousands(minutes / 60);
            if minutes % 60 == 0 { format!("{hours} Std.") } else { format!("{hours} Std. {} Min.", minutes % 60) }
        }
    }
}

fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000_000 { format!("{:.1} GB", bytes as f64 / 1e9).replace('.', ",") } else { format!("{} MB", bytes / 1_000_000) }
}

/// Names, selected index and note. A model entered by hand in settings.json is listed last.
fn choices(all: &[mistral::Model], id: &str) -> (ModelRc<SharedString>, i32, SharedString) {
    let i = all.iter().position(|m| m.id == id);
    let own = i.is_none().then(|| id.into());
    (list(all.iter().map(|m| m.name.into()).chain(own)), i.unwrap_or(all.len()) as i32, i.map_or("Aus settings.json", |i| all[i].note).into())
}

impl Ctx {
    /// Runs on the UI thread, from any thread.
    fn on_ui(&self, f: impl FnOnce(&Ctx, App) + Send + 'static) {
        let ctx = self.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = ctx.app.upgrade() {
                f(&ctx, app);
            }
        });
    }

    fn change(&self, f: impl FnOnce(&mut Settings)) {
        {
            let mut s = self.shared.lock().unwrap();
            f(&mut s.settings);
            s.settings.save();
        }
        self.show_settings();
        self.configure_overlay();
    }

    /// Loads the models ahead of the first dictation.
    fn warm_up(&self) {
        let s = self.shared.lock().unwrap();
        if s.ready() {
            let _ = self.worker.send(worker::Job::Prepare(s.settings.clone()));
        }
    }

    fn configure_overlay(&self) {
        let s = self.shared.lock().unwrap();
        self.overlay.send(Cmd::Config {
            show_idle: s.settings.show_idle_bar,
            hint: format!("Klicken oder {} halten zum Diktieren", chord_name(&s.settings.hotkey)),
        });
    }

    fn show_settings(&self) {
        let Some(app) = self.app.upgrade() else { return };
        let st = app.global::<Store>();
        let sh = self.shared.lock().unwrap();
        let s = &sh.settings;
        st.set_ready(sh.ready());
        st.set_has_key(!sh.key.is_empty());
        st.set_hotkey(chord_name(&s.hotkey).into());
        st.set_engine((s.engine == Engine::Mistral) as i32);
        st.set_device((s.device == Device::Cpu) as i32);
        st.set_cleanup(s.cleanup as i32);
        st.set_tone_chat(s.tone_chat as i32);
        st.set_tone_mail(s.tone_mail as i32);
        st.set_tone_other(s.tone_other as i32);
        st.set_prompt_level(s.prompt_level as i32);
        st.set_prompt_apps((&s.prompt_apps).into());
        st.set_theme(s.theme as i32);
        st.set_sounds(s.sounds);
        st.set_idle_bar(s.show_idle_bar);
        st.set_autostart(s.autostart);
        st.set_language(LANGUAGES.iter().position(|l| l.0 == s.language).unwrap_or(0) as i32);
        st.set_words_list(list(s.dictionary.iter().map(Into::into)));
        st.set_snippets(ModelRc::new(VecModel::from_iter(
            s.snippets.iter().map(|s| SnippetItem { trigger: (&s.trigger).into(), text: (&s.text).into() }),
        )));
        let (names, i, note) = choices(&mistral::SPEECH, &s.mistral_speech_model);
        st.set_mistral_speech_models(names);
        st.set_mistral_speech_model(i);
        st.set_mistral_speech_note(note);
        let (names, i, note) = choices(&mistral::TEXT, &s.mistral_text_model);
        st.set_mistral_text_models(names);
        st.set_mistral_text_model(i);
        st.set_mistral_text_note(note);
        let active = s.speech_model.clone();
        drop(sh);
        self.show_models(&app, &active);
    }

    fn show_models(&self, app: &App, active: &str) {
        let d = self.downloads.lock().unwrap();
        let item = |m: &models::Model| {
            let s = d.get(m.file);
            ModelItem {
                file: m.file.into(),
                name: m.name.into(),
                note: m.note.into(),
                size: size_text(m.size).into(),
                installed: models::installed(m.file),
                active: m.file == active,
                progress: s.filter(|s| s.running).map_or(-1.0, |s| s.progress),
                error: s.map(|s| s.error.clone()).unwrap_or_default().into(),
            }
        };
        let st = app.global::<Store>();
        let rows: Vec<ModelItem> = models::SPEECH.iter().map(item).collect();
        // Update in place so that hovering a row is not interrupted by progress ticks.
        let model = st.get_speech_models();
        if model.row_count() == rows.len() {
            for (i, r) in rows.into_iter().enumerate() {
                if model.row_data(i).as_ref() != Some(&r) {
                    model.set_row_data(i, r);
                }
            }
        } else {
            st.set_speech_models(ModelRc::new(VecModel::from(rows)));
        }
        st.set_text_model(item(&models::TEXT));
    }

    fn show_stats(&self) {
        let Some(app) = self.app.upgrade() else { return };
        let st = app.global::<Store>();
        let sh = self.shared.lock().unwrap();
        let stats = &sh.stats;
        let streak = stats.streak(stats::today());
        st.set_streak(if streak == 1 { "1 Tag".into() } else { format!("{streak} Tage").into() });
        st.set_words(thousands(stats.total_words).into());
        st.set_wpm(stats.wpm());
        st.set_keyboard_wpm(stats::KEYBOARD_WPM as i32);
        st.set_recording_time(duration_text(stats.total_seconds).into());
        st.set_typing_time(stats.typing_seconds().map(duration_text).unwrap_or_default().into());
        st.set_saved_time(stats.saved_seconds().map(duration_text).unwrap_or_default().into());
    }

    fn show_microphones(&self) {
        // Listing devices can block for a moment, so not on the UI thread.
        let ctx = self.clone();
        std::thread::spawn(move || {
            let names = audio::input_devices();
            ctx.on_ui(move |ctx, app| {
                let current = ctx.shared.lock().unwrap().settings.microphone.clone();
                let mut all = vec![DEFAULT_MIC.to_string()];
                all.extend(names);
                if !current.is_empty() && !all.contains(&current) {
                    all.push(current.clone()); // unplugged right now
                }
                let st = app.global::<Store>();
                st.set_microphone(all.iter().position(|n| *n == current).unwrap_or(0) as i32);
                if !st.get_microphones().iter().eq(all.iter().map(SharedString::from)) {
                    st.set_microphones(list(all.iter().map(Into::into)));
                }
            });
        });
    }

    fn toast(&self, text: &str) {
        let Some(app) = self.app.upgrade() else { return };
        app.set_toast(text.into());
        let (weak, text) = (self.app.clone(), SharedString::from(text));
        slint::Timer::single_shot(Duration::from_millis(1800), move || {
            if let Some(app) = weak.upgrade().filter(|a| a.get_toast() == text) {
                app.set_toast("".into());
            }
        });
    }

    fn download(&self, file: &str) {
        let Some(m) = models::find(file) else { return };
        let cancel = {
            let mut d = self.downloads.lock().unwrap();
            let s = d.entry(m.file).or_default();
            if s.running {
                return;
            }
            *s = DownloadState { running: true, ..Default::default() };
            s.cancel.clone()
        };
        self.show_settings();
        let ctx = self.clone();
        std::thread::spawn(move || {
            let refresh = |ctx: &Ctx| {
                ctx.on_ui(|ctx, app| {
                    let active = ctx.shared.lock().unwrap().settings.speech_model.clone();
                    ctx.show_models(&app, &active)
                })
            };
            let result = models::download(m, &cancel, |p| {
                ctx.downloads.lock().unwrap().get_mut(m.file).unwrap().progress = p;
                refresh(&ctx);
            });
            {
                let mut d = ctx.downloads.lock().unwrap();
                let s = d.get_mut(m.file).unwrap();
                s.running = false;
                s.error = result.as_ref().err().cloned().unwrap_or_default();
            }
            let ok = result.is_ok();
            ctx.on_ui(move |ctx, _| {
                // A freshly loaded speech model replaces a missing one.
                if ok && m.file != models::TEXT.file && !models::installed(&ctx.shared.lock().unwrap().settings.speech_model) {
                    ctx.change(|s| s.speech_model = m.file.into());
                } else {
                    ctx.show_settings();
                }
                if ok {
                    ctx.warm_up();
                }
            });
        });
    }

    fn save_key(&self, key: &str) {
        let key = key.trim().to_string();
        let Some(app) = self.app.upgrade() else { return };
        if key.is_empty() {
            return;
        }
        let st = app.global::<Store>();
        st.set_key_busy(true);
        st.set_key_status("".into());
        let ctx = self.clone();
        std::thread::spawn(move || {
            let check = mistral::check_key(&key);
            ctx.on_ui(move |ctx, app| {
                let st = app.global::<Store>();
                st.set_key_busy(false);
                match check {
                    Err(e) => st.set_key_status(e.into()),
                    Ok(()) => match save_api_key(&key) {
                        Err(e) => st.set_key_status(format!("Speichern fehlgeschlagen: {}", e.message()).into()),
                        Ok(()) => {
                            ctx.shared.lock().unwrap().key = key;
                            ctx.show_settings();
                            ctx.toast("API-Key gespeichert");
                        }
                    },
                }
            });
        });
    }

    fn connect(&self, app: &App) {
        let st = app.global::<Store>();
        macro_rules! on {
            ($name:ident, |$ctx:ident $(, $arg:ident)*| $body:expr) => {{
                let $ctx = self.clone();
                st.$name(move |$($arg),*| { $body; });
            }};
        }
        on!(on_set_int, |ctx, name, i| ctx.set_int(&name, i));
        on!(on_set_bool, |ctx, name, v| {
            ctx.change(|s| match name.as_str() {
                "sounds" => s.sounds = v,
                "idle-bar" => s.show_idle_bar = v,
                "autostart" => {
                    s.autostart = v;
                    set_autostart(v);
                }
                _ => {}
            })
        });
        on!(on_save_key, |ctx, k| ctx.save_key(&k));
        on!(on_download, |ctx, f| ctx.download(&f));
        on!(on_cancel_download, |ctx, f| {
            if let Some(d) = ctx.downloads.lock().unwrap().get(f.as_str()) {
                d.cancel.store(true, Ordering::Relaxed);
            }
        });
        on!(on_select_model, |ctx, f| {
            if models::installed(&f) {
                ctx.change(|s| s.speech_model = f.to_string())
            }
        });
        on!(on_delete_model, |ctx, f| {
            if let Some(m) = models::find(&f) {
                if std::fs::remove_file(models::path(m.file)).is_err() {
                    ctx.toast("Das Modell wird gerade verwendet");
                }
                ctx.show_settings();
            }
        });
        on!(on_capture_hotkey, |ctx| {
            if let Some(app) = ctx.app.upgrade() {
                app.global::<Store>().set_capture_error("".into());
                app.global::<Store>().set_capturing(true);
                hotkey::capture(true);
            }
        });
        on!(on_refresh_microphones, |ctx| ctx.show_microphones());
        on!(on_save_prompt_apps, |ctx, t| {
            ctx.change(|s| s.prompt_apps = t.trim().into());
        });
        on!(on_add_word, |ctx, w| {
            let w = w.trim().to_string();
            ctx.change(|s| {
                if !w.is_empty() && !s.dictionary.contains(&w) {
                    s.dictionary.insert(0, w);
                }
            })
        });
        on!(on_remove_word, |ctx, i| ctx.change(|s| {
            if (i as usize) < s.dictionary.len() {
                s.dictionary.remove(i as usize);
            }
        }));
        on!(on_add_snippet, |ctx, t, x| {
            let (trigger, text) = (t.trim().to_string(), x.trim().to_string());
            ctx.change(|s| {
                if !trigger.is_empty() && !text.is_empty() {
                    s.snippets.retain(|o| o.trigger != trigger);
                    s.snippets.insert(0, Snippet { trigger, text });
                }
            })
        });
        on!(on_remove_snippet, |ctx, i| ctx.change(|s| {
            if (i as usize) < s.snippets.len() {
                s.snippets.remove(i as usize);
            }
        }));
    }

    fn set_int(&self, name: &str, i: i32) {
        let level = [Cleanup::Off, Cleanup::Light, Cleanup::Medium, Cleanup::Strong][i.clamp(0, 3) as usize];
        let tone = [Tone::Formal, Tone::Casual, Tone::VeryCasual][i.clamp(0, 2) as usize];
        let mic = self.app.upgrade().and_then(|a| a.global::<Store>().get_microphones().row_data(i as usize)).unwrap_or_default();
        let pick = |all: &[mistral::Model], id: &mut String| {
            if let Some(m) = all.get(i as usize) {
                *id = m.id.into();
            }
        };
        self.change(|s| match name {
            "engine" => s.engine = if i == 1 { Engine::Mistral } else { Engine::Local },
            "device" => s.device = if i == 1 { Device::Cpu } else { Device::Auto },
            "cleanup" => s.cleanup = level,
            "prompt-level" => s.prompt_level = level,
            "tone-chat" => s.tone_chat = tone,
            "tone-mail" => s.tone_mail = tone,
            "tone-other" => s.tone_other = tone,
            "theme" => s.theme = [Theme::System, Theme::Light, Theme::Dark][i.clamp(0, 2) as usize],
            "language" => s.language = LANGUAGES[(i as usize).min(LANGUAGES.len() - 1)].0.into(),
            "mistral-speech-model" => pick(&mistral::SPEECH, &mut s.mistral_speech_model),
            "mistral-text-model" => pick(&mistral::TEXT, &mut s.mistral_text_model),
            "microphone" => s.microphone = if i == 0 { String::new() } else { mic.to_string() },
            _ => {}
        });
        match name {
            "microphone" => self.show_microphones(),
            "theme" => self.apply_theme(),
            _ => {}
        }
    }

    fn apply_theme(&self) {
        let Some(app) = self.app.upgrade() else { return };
        let dark = self.shared.lock().unwrap().settings.theme.is_dark();
        app.set_dark(dark);
        if let Some(h) = hwnd(&app) {
            let v = dark as i32;
            let _ = unsafe { DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const i32 as *const _, 4) };
        }
    }

    fn captured(&self, keys: Vec<u16>) {
        self.on_ui(move |ctx, app| {
            let st = app.global::<Store>();
            st.set_capturing(false);
            if keys.is_empty() {
                return;
            }
            if !chord_ok(&keys) {
                st.set_capture_error(format!("{} geht nicht – nimm zwei Tasten mit Strg, Alt, Win oder Umschalt oder eine F-Taste.", chord_name(&keys)).into());
                return;
            }
            hotkey::set_chord(keys.clone());
            ctx.change(|s| s.hotkey = keys);
        });
    }
}

fn hwnd(app: &App) -> Option<HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match app.window().window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut _)),
        _ => None,
    }
}

const CAPTION: f32 = 36.0;

/// Removes the caption bar but keeps the system's own buttons, snap layouts and
/// resizing: DWM draws the buttons into the glass and answers their hit tests.
unsafe extern "system" fn frame_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    use windows::Win32::UI::HiDpi::*;
    let dpi = GetDpiForWindow(h);
    let border = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
    match msg {
        WM_NCCALCSIZE if wp.0 != 0 => {
            let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
            let top = p.rgrc[0].top;
            let r = DefSubclassProc(h, msg, wp, lp);
            p.rgrc[0].top = top + if IsZoomed(h).as_bool() { border } else { 0 };
            return r;
        }
        WM_NCHITTEST => {
            let mut r = LRESULT(0);
            if DwmDefWindowProc(h, msg, wp, lp, &mut r).as_bool() {
                return r;
            }
            let hit = DefSubclassProc(h, msg, wp, lp);
            if hit.0 != HTCLIENT as isize {
                return hit;
            }
            let mut rect = RECT::default();
            let _ = GetWindowRect(h, &mut rect);
            let y = (lp.0 >> 16) as i16 as i32 - rect.top;
            if y < border && !IsZoomed(h).as_bool() {
                return LRESULT(HTTOP as isize);
            }
            if y < (CAPTION * dpi as f32 / 96.0) as i32 {
                return LRESULT(HTCAPTION as isize);
            }
            return hit;
        }
        _ => {}
    }
    // Hover and press states of the caption buttons
    let mut r = LRESULT(0);
    if matches!(msg, WM_NCMOUSELEAVE | WM_NCMOUSEMOVE) && DwmDefWindowProc(h, msg, wp, lp, &mut r).as_bool() {
        return r;
    }
    DefSubclassProc(h, msg, wp, lp)
}

/// Acrylic behind the whole window.
fn apply_glass(app: &App) {
    let Some(h) = hwnd(app) else { return };
    unsafe {
        let v = DWMSBT_TRANSIENTWINDOW.0;
        let backdrop = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &v as *const i32 as *const _, 4).is_ok();
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(h, &margins);
        app.set_glass(backdrop);
        let _ = SetWindowSubclass(h, Some(frame_proc), 1, 0);
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn show_window(ctx: &Ctx, app: &App) {
    ctx.apply_theme();
    ctx.show_settings();
    ctx.show_stats();
    ctx.show_microphones();
    let _ = app.show();
    app.window().set_minimized(false);
    let ctx = ctx.clone();
    // The native window only exists after the event loop has processed show().
    slint::Timer::single_shot(Duration::from_millis(1), move || {
        if let Some(app) = ctx.app.upgrade() {
            apply_glass(&app);
            ctx.apply_theme();
            if let Some(h) = hwnd(&app) {
                let _ = unsafe { SetForegroundWindow(h) };
            }
        }
    });
}

fn tray(ctx: &Ctx) -> Result<tray_icon::TrayIcon, String> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
    let menu = Menu::new();
    let open = MenuItem::with_id("open", "Whispreply öffnen", true, None);
    let quit = MenuItem::with_id("quit", "Beenden", true, None);
    menu.append_items(&[&open, &PredefinedMenuItem::separator(), &quit]).map_err(|e| e.to_string())?;
    let c = ctx.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| match e.id.0.as_str() {
        "open" => c.on_ui(|ctx, app| show_window(ctx, &app)),
        _ => {
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        }
    })));
    let c = ctx.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
            c.on_ui(|ctx, app| show_window(ctx, &app));
        }
    }));
    // Resource 1 is the icon embedded by build.rs.
    let icon = tray_icon::Icon::from_resource(1, Some((32, 32))).map_err(|e| e.to_string())?;
    TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Whispreply")
        .with_icon(icon)
        .build()
        .map_err(|e| e.to_string())
}

pub fn run(hidden: bool, show_event: HANDLE) -> Result<(), Box<dyn std::error::Error>> {
    let shared = Arc::new(Mutex::new(Shared { settings: Settings::load(), key: load_api_key(), stats: Stats::load() }));
    let app = App::new()?;
    let (tx, rx) = channel();

    let t = tx.clone();
    let overlay = overlay::start(move |c| {
        let _ = t.send(Event::Click(c));
    });
    let t = tx.clone();
    let worker = worker::start(move |r| {
        let _ = t.send(Event::Reply(r));
    });
    let ctx = Ctx { app: app.as_weak(), shared: shared.clone(), overlay: overlay.clone(), downloads: Default::default(), worker: worker.clone() };

    let (ktx, krx) = channel();
    hotkey::start(shared.lock().unwrap().settings.hotkey.clone(), ktx);
    std::thread::spawn(move || {
        for k in krx {
            let _ = tx.send(Event::Key(k));
        }
    });

    let (c1, c2, c3) = (ctx.clone(), ctx.clone(), ctx.clone());
    let ui = Ui {
        stats_changed: Box::new(move || c1.on_ui(|ctx, _| ctx.show_stats())),
        show_setup: Box::new(move || {
            c2.on_ui(|ctx, app| {
                app.set_page(0);
                show_window(ctx, &app)
            })
        }),
        hotkey_captured: Box::new(move |k| c3.captured(k)),
    };
    let controller = Controller::new(shared.clone(), overlay, worker, ui);
    std::thread::Builder::new().name("controller".into()).spawn(move || controller.run(rx))?;

    let st = app.global::<Store>();
    st.set_version(env!("CARGO_PKG_VERSION").into());
    st.set_languages(list(LANGUAGES.iter().map(|l| l.1.into())));
    ctx.connect(&app);
    ctx.show_settings();
    ctx.configure_overlay();
    ctx.warm_up();

    // Finding the GPU starts the Vulkan driver, which takes a moment.
    let c = ctx.clone();
    std::thread::spawn(move || {
        let gpu = engine::gpu_name().unwrap_or_default();
        c.on_ui(move |_, app| app.global::<Store>().set_gpu(gpu.into()));
    });

    // A second start of the .exe asks this one to show its window.
    let (c, ev) = (ctx.clone(), show_event.0 as isize);
    std::thread::spawn(move || loop {
        unsafe { windows::Win32::System::Threading::WaitForSingleObject(HANDLE(ev as *mut _), u32::MAX) };
        c.on_ui(|ctx, app| show_window(ctx, &app));
    });

    // Follows the system when it switches between light and dark.
    let theme_timer = slint::Timer::default();
    let c = ctx.clone();
    theme_timer.start(slint::TimerMode::Repeated, Duration::from_secs(2), move || {
        let dark = c.shared.lock().unwrap().settings.theme.is_dark();
        if c.app.upgrade().is_some_and(|a| a.get_dark() != dark) {
            c.apply_theme();
        }
    });

    app.window().on_close_requested(|| slint::CloseRequestResponse::HideWindow);
    let _tray = tray(&ctx).map_err(|e| crate::log(&format!("tray icon: {e}")));
    if let Some(p) = std::env::var("WHISPREPLY_PAGE").ok().and_then(|p| p.parse().ok()) {
        app.set_page(p);
    }
    if !hidden {
        show_window(&ctx, &app);
    }
    slint::run_event_loop_until_quit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn number_formats() {
        assert_eq!(super::thousands(1_234_567), "1.234.567");
        assert_eq!(super::thousands(12), "12");
        assert_eq!(super::size_text(2_147_023_008), "2,1 GB");
        assert_eq!(super::duration_text(0.0), "0 Sek.");
        assert_eq!(super::duration_text(59.6), "1 Min.");
        assert_eq!(super::duration_text(129.3), "2 Min. 9 Sek.");
        assert_eq!(super::duration_text(0.25), "< 1 Sek.");
        assert_eq!(super::duration_text(7199.8), "2 Std.");
        assert_eq!(super::duration_text(7320.0), "2 Std. 2 Min.");
    }
}
