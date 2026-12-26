//! Command line for checks without microphone and window:
//!   whispreply --transcribe a.wav [b.wav ...] [--mistral] [--cpu] [--strong|--light|--off] [--app Discord.exe]
//!   whispreply --clean "raw text"
//!   whispreply --download ggml-base-q5_1.bin
//!   whispreply --demo
use crate::settings::*;
use crate::worker::{Models, Request};
use crate::{audio, cleanup, engine};
use std::time::Instant;

pub fn run(args: &[String]) -> i32 {
    unsafe {
        use windows::Win32::System::Console::*;
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    let has = |f: &str| args.iter().any(|a| a == f);
    let mut s = Settings::load();
    s.engine = if has("--mistral") { Engine::Mistral } else { Engine::Local };
    s.device = if has("--cpu") { Device::Cpu } else { Device::Auto };
    for (f, c) in [("--off", Cleanup::Off), ("--light", Cleanup::Light), ("--medium", Cleanup::Medium), ("--strong", Cleanup::Strong)] {
        if has(f) {
            s.cleanup = c;
            s.prompt_level = c;
        }
    }
    let app = args.iter().position(|a| a == "--app").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default();
    match args[0].as_str() {
        "--transcribe" => {
            println!("GPU: {:?}", engine::gpu_name());
            let mut m = Models::default();
            for file in args[1..].iter().filter(|a| a.ends_with(".wav")) {
                let pcm = match std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| audio::read_wav(&b)) {
                    Ok(p) => p,
                    Err(e) => {
                        println!("{file}: {e}");
                        return 1;
                    }
                };
                let secs = pcm.len() as f32 / 16000.0;
                let req = Request { id: 0, pcm, settings: s.clone(), key: load_api_key(), app: app.clone(), title: String::new() };
                let t = Instant::now();
                match m.process(&req) {
                    Ok(Some(o)) => println!("[{secs:.1} s in {} ms]\n  raw:  {}\n  text: {}{}", t.elapsed().as_millis(), o.raw, o.text, o.note.map_or(String::new(), |n| format!("\n  note: {n}"))),
                    Ok(None) => println!("[{secs:.1} s in {} ms] no speech", t.elapsed().as_millis()),
                    Err(e) => {
                        println!("error: {e}");
                        return 1;
                    }
                }
            }
            0
        }
        "--clean" => {
            let _ = engine::gpu_name();
            let Some(mut l) = engine::Llm::load(&crate::models::path(crate::models::TEXT.file), s.device == Device::Auto) else {
                println!("text model missing");
                return 1;
            };
            let tone = cleanup::tone_for(&s, cleanup::app_kind(&app, "", &s.prompt_apps));
            let app_is_prompt = cleanup::app_kind(&app, "", &s.prompt_apps) == cleanup::AppKind::Prompt;
            for raw in args[1..].iter().filter(|a| !a.starts_with("--") && **a != app) {
                let t = Instant::now();
                if app_is_prompt && crate::prompts::wanted(raw, &s) {
                    for level in crate::prompts::attempts(s.prompt_level) {
                        let out = l.run(&cleanup::mistral_prompt(&crate::prompts::messages(raw, &s, level)), raw.len() / 2 + 160);
                        let ok = out.as_deref().and_then(|o| crate::prompts::accept(raw, o, level));
                        println!("[{} ms]\n  raw:  {raw}\n  prompt {level:?}: {}", t.elapsed().as_millis(), ok.clone().unwrap_or_else(|| format!("REJECTED {out:?}")));
                        if ok.is_some() {
                            break;
                        }
                    }
                    continue;
                }
                let out = l.run(&cleanup::mistral_prompt(&cleanup::messages(raw, &s, tone)), raw.len() / 2 + 64);
                let ok = out.as_deref().and_then(|o| cleanup::accept(raw, o, s.cleanup)).map(|o| cleanup::apply_tone(o, tone));
                println!("[{} ms]\n  raw:  {raw}\n  text: {}", t.elapsed().as_millis(), ok.unwrap_or_else(|| format!("REJECTED {out:?}")));
            }
            0
        }
        "--download" => {
            let Some(m) = args.get(1).and_then(|f| crate::models::find(f)) else {
                println!("unknown model");
                return 2;
            };
            match crate::models::download(m, &std::sync::atomic::AtomicBool::new(false), |_| {}) {
                Ok(()) => println!("{}", crate::models::path(m.file).display()),
                Err(e) => {
                    println!("error: {e}");
                    return 1;
                }
            }
            0
        }
        // Shows every state of the pill for a few seconds without recording or typing anything.
        "--demo" => {
            use crate::overlay::{self, Cmd};
            let o = overlay::start(|_| {});
            let wait = |ms| std::thread::sleep(std::time::Duration::from_millis(ms));
            o.send(Cmd::Config { show_idle: s.show_idle_bar, hint: String::new() });
            wait(1500);
            let Ok(rec) = audio::Recorder::start(&s.microphone) else { return 1 };
            o.send(Cmd::Listening { meter: rec.meter(), locked: false, prompt: false });
            wait(2500);
            o.send(Cmd::Listening { meter: rec.meter(), locked: true, prompt: true });
            wait(2500);
            o.send(Cmd::Working);
            wait(1500);
            o.send(Cmd::Idle);
            o.send(Cmd::Notice("Nichts verstanden – stimmt das Mikrofon?".into()));
            wait(6000);
            0
        }
        _ => {
            println!("unknown option {}", args[0]);
            2
        }
    }
}
