//! Global push-to-talk key via a low-level keyboard hook.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Marks our own synthetic input so the hook ignores it.
pub const INJECTED_TAG: usize = 0x5748_5350;

#[derive(Debug, Clone, PartialEq)]
pub enum Key {
    /// The whole chord is down.
    Down,
    /// The chord was let go.
    Up,
    /// Space while the chord is held: keep recording without holding.
    Lock,
    /// Another key made this a normal Windows shortcut.
    Interrupted,
    Escape,
    PasteLast,
    /// Result of `capture()`.
    Captured(Vec<u16>),
}

struct State {
    tx: Sender<Key>,
    chord: Vec<u16>,
    held: Vec<u16>,
    active: bool,
    capture: Option<Vec<u16>>,
    swallowed: Vec<u16>,
    /// Keys the hook still has to send, as (virtual key, is_up).
    replay: Vec<(u16, bool)>,
    /// Last key-down of Win, auto-repeat included.
    win_seen: Option<Instant>,
}

const WIN: u16 = 0x5B;
/// Longer than the slowest auto-repeat delay: without a repeat for this long, Win is not held any more.
const WIN_STALE: Duration = Duration::from_millis(1200);
/// Programs that hook the keyboard later are asked first, and Windows drops slow hooks silently.
const REHOOK_MS: u32 = 10_000;

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Set by the controller while Escape should cancel a dictation.
pub static RECORDING: AtomicBool = AtomicBool::new(false);
/// The user pressed a normal key since the last insertion.
pub static TYPED: AtomicBool = AtomicBool::new(true);

/// Left and right modifiers count as the same key.
fn normalize(vk: u16) -> u16 {
    match vk {
        0xA0 | 0xA1 => 0x10,
        0xA2 | 0xA3 => 0x11,
        0xA4 | 0xA5 => 0x12,
        0x5C => 0x5B,
        v => v,
    }
}

fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B)
}

pub fn start(chord: Vec<u16>, tx: Sender<Key>) {
    *STATE.lock().unwrap() = Some(State { tx, chord, held: vec![], active: false, capture: None, swallowed: vec![], replay: vec![], win_seen: None });
    std::thread::Builder::new()
        .name("hotkey".into())
        .spawn(|| unsafe {
            let mut current = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) {
                Ok(h) => h,
                Err(e) => return crate::log(&format!("keyboard hook failed: {e}")),
            };
            SetTimer(None, 0, REHOOK_MS, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let idle = || STATE.lock().is_ok_and(|s| s.as_ref().is_some_and(|s| s.held.is_empty()));
                if msg.message == WM_TIMER && idle() {
                    if let Ok(new) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) {
                        let _ = UnhookWindowsHookEx(current);
                        current = new;
                    }
                }
                DispatchMessageW(&msg);
            }
        })
        .unwrap();
}

pub fn set_chord(chord: Vec<u16>) {
    if let Some(s) = STATE.lock().unwrap().as_mut() {
        s.chord = chord;
        s.active = false;
    }
}

/// The next chord the user presses is reported as `Key::Captured`.
pub fn capture(on: bool) {
    if let Some(s) = STATE.lock().unwrap().as_mut() {
        s.capture = on.then(Vec::new);
    }
}

impl State {
    /// Returns true if the key must not reach other programs.
    fn on_key(&mut self, vk: u16, down: bool) -> bool {
        let repeat = down && self.held.contains(&vk);
        if down && !repeat {
            self.held.push(vk);
        } else if !down {
            self.held.retain(|k| *k != vk);
        }

        if let Some(cap) = &mut self.capture {
            if down {
                if vk == 0x1B {
                    self.capture = None;
                    let _ = self.tx.send(Key::Captured(vec![]));
                } else if !cap.contains(&vk) && cap.len() < 3 {
                    cap.push(vk);
                }
            } else if !cap.is_empty() {
                let mut keys = std::mem::take(cap);
                self.capture = None;
                keys.sort_by_key(|k| (!is_modifier(*k), if *k == 0x5B { 0x13 } else { *k }));
                let _ = self.tx.send(Key::Captured(keys));
            }
            return true;
        }

        if down && vk == WIN {
            self.win_seen = Some(Instant::now());
        }
        let in_chord = self.chord.contains(&vk);
        if !down {
            if let Some(i) = self.swallowed.iter().position(|k| *k == vk) {
                self.swallowed.remove(i);
                if self.active && in_chord {
                    self.active = false;
                    let _ = self.tx.send(Key::Up);
                }
                return true;
            }
        }

        if self.active {
            if in_chord && !down {
                self.active = false;
                let _ = self.tx.send(Key::Up);
                // a swallowed trigger key must not produce a lone key-up either
                return !is_modifier(vk);
            }
            if in_chord {
                return !is_modifier(vk) || self.swallowed.contains(&vk); // auto-repeat
            }
            if down && !repeat {
                return match vk {
                    0x20 => {
                        self.active = false;
                        self.swallowed.push(vk);
                        let _ = self.tx.send(Key::Lock);
                        true
                    }
                    0x1B => {
                        self.active = false;
                        self.swallowed.push(vk);
                        let _ = self.tx.send(Key::Escape);
                        true
                    }
                    _ => {
                        self.active = false;
                        let _ = self.tx.send(Key::Interrupted);
                        self.reveal_win(vk)
                    }
                };
            }
            return down && self.swallowed.contains(&vk);
        }
        if down && self.swallowed.contains(&vk) {
            return true; // auto-repeat of a swallowed key
        }
        if down && !repeat && !in_chord && self.reveal_win(vk) {
            return true;
        }

        let complete = !self.chord.is_empty()
            && in_chord
            && down
            && !repeat
            && self.held.len() == self.chord.len()
            && self.chord.iter().all(|k| self.held.contains(k));
        if complete {
            self.active = true;
            let _ = self.tx.send(Key::Down);
            if vk == WIN {
                // Hidden from everyone else: Start menu and launchers open on a lone Win key.
                self.swallowed.push(vk);
                return true;
            }
            if self.chord.iter().any(|k| *k == WIN || *k == 0x12) {
                self.mask_menu_key();
            }
            return !is_modifier(vk);
        }
        if down && !repeat && vk == 0x1B && RECORDING.load(Ordering::Relaxed) {
            self.swallowed.push(vk);
            let _ = self.tx.send(Key::Escape);
            return true;
        }
        if down && !repeat && vk == b'Z' as u16 && self.held.len() == 3 && self.held.contains(&0x12) && self.held.contains(&0x10) {
            self.swallowed.push(vk);
            self.mask_menu_key();
            let _ = self.tx.send(Key::PasteLast);
            return true;
        }
        if down && !is_modifier(vk) {
            TYPED.store(true, Ordering::Relaxed);
        }
        false
    }

    /// The hidden Win key turned out to be part of a normal shortcut, so send both again.
    fn reveal_win(&mut self, vk: u16) -> bool {
        let Some(i) = self.swallowed.iter().position(|k| *k == WIN) else { return false };
        self.swallowed.remove(i);
        self.replay.extend([(WIN, false), (vk, false)]);
        true
    }

    /// An unassigned key press between Win/Alt down and up keeps the Start menu closed.
    fn mask_menu_key(&mut self) {
        self.replay.extend([(0xE8, false), (0xE8, true)]);
    }

    /// Key-ups are lost while the lock screen or an elevated window has focus.
    fn drop_stale_keys(&mut self, current: u16) {
        // Windows never saw a swallowed Win key, so only its auto-repeat tells whether it is held.
        let win_hidden = self.swallowed.contains(&WIN);
        let win_held = win_hidden && self.win_seen.is_some_and(|t| t.elapsed() < WIN_STALE);
        if win_hidden && !win_held && current != WIN {
            self.swallowed.retain(|k| *k != WIN);
        }
        self.held.retain(|k| {
            *k == current || (*k == WIN && win_held) || unsafe {
                GetAsyncKeyState(*k as i32) < 0 || (*k == WIN && GetAsyncKeyState(0x5C) < 0)
            }
        });
    }
}

/// Sends (virtual key, is_up) pairs.
pub fn send_keys(keys: &[(u16, bool)]) {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(vk, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }
                        | if matches!(vk, 0x21..=0x2E | 0x5B | 0x5C) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) },
                    dwExtraInfo: INJECTED_TAG,
                    ..Default::default()
                },
            },
        })
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != INJECTED_TAG {
            let down = matches!(wp.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let vk = normalize(k.vkCode as u16);
            let (swallow, replay) = STATE
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|s| {
                        if down {
                            s.drop_stale_keys(vk);
                        }
                        (s.on_key(vk, down), std::mem::take(&mut s.replay))
                    })
                })
                .unwrap_or_default();
            if !replay.is_empty() {
                send_keys(&replay);
            }
            if swallow {
                return LRESULT(1);
            }
        }
    }
    CallNextHookEx(None, code, wp, lp)
}

/// German key names, e.g. "Strg + Win".
pub fn chord_name(chord: &[u16]) -> String {
    chord.iter().map(|k| key_name(*k)).collect::<Vec<_>>().join(" + ")
}

pub fn key_name(vk: u16) -> String {
    match vk {
        0x10 => "Umschalt".into(),
        0x11 => "Strg".into(),
        0x12 => "Alt".into(),
        0x5B => "Win".into(),
        0x20 => "Leertaste".into(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        _ => unsafe {
            let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC_EX);
            let ext = if scan & 0xFF00 != 0 || (0x21..=0x2E).contains(&vk) { 1 << 24 } else { 0 };
            let mut buf = [0u16; 32];
            let n = GetKeyNameTextW((((scan & 0xFF) << 16) | ext) as i32, &mut buf);
            if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { format!("Taste {vk}") }
        },
    }
}

/// A chord must not block normal typing.
pub fn chord_ok(chord: &[u16]) -> bool {
    let mods = chord.iter().filter(|k| is_modifier(**k)).count();
    let special = chord.iter().any(|k| matches!(*k, 0x70..=0x87 | 0x13 | 0x2D | 0x91));
    (chord.len() >= 2 && mods >= 1) || (chord.len() == 1 && special)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn state(chord: &[u16]) -> (State, Receiver<Key>) {
        let (tx, rx) = channel();
        (State { tx, chord: chord.to_vec(), held: vec![], active: false, capture: None, swallowed: vec![], replay: vec![], win_seen: None }, rx)
    }
    fn got(rx: &Receiver<Key>) -> Vec<Key> {
        rx.try_iter().collect()
    }

    #[test]
    fn hold_and_release_in_any_order() {
        for (a, b) in [(0x11, 0x5B), (0x5B, 0x11)] {
            let (mut s, rx) = state(&[0x11, 0x5B]);
            // Win is hidden from other programs when it completes the chord
            let hidden = b == WIN;
            assert!(!s.on_key(a, true));
            assert_eq!(s.on_key(b, true), hidden);
            assert_eq!(s.on_key(b, true), hidden); // auto-repeat
            assert!(!s.on_key(a, false));
            assert_eq!(s.on_key(b, false), hidden);
            assert!(s.swallowed.is_empty());
            assert_eq!(got(&rx), [Key::Down, Key::Up]);
        }
    }

    #[test]
    fn other_shortcuts_are_left_alone() {
        let (mut s, rx) = state(&[0x11, 0x5B]);
        s.on_key(0x11, true);
        s.on_key(0x5B, true);
        assert!(s.on_key(0x27, true)); // Ctrl+Win+Right switches desktops
        assert_eq!(s.replay, [(0x5B, false), (0x27, false)]);
        assert!(!s.on_key(0x27, false));
        assert!(!s.on_key(0x5B, false));
        assert_eq!(got(&rx), [Key::Down, Key::Interrupted]);
        let (mut s, rx) = state(&[0x11, 0x5B]);
        s.on_key(0x10, true);
        s.on_key(0x11, true);
        s.on_key(0x5B, true);
        assert_eq!(got(&rx), []); // Shift+Ctrl+Win is a different chord
    }

    #[test]
    fn space_locks_and_is_swallowed() {
        let (mut s, rx) = state(&[0x11, 0x5B]);
        s.on_key(0x11, true);
        s.on_key(0x5B, true);
        assert!(s.on_key(0x20, true));
        assert!(s.on_key(0x20, true));
        assert!(s.on_key(0x20, false));
        s.on_key(0x11, false);
        s.on_key(0x5B, false);
        assert_eq!(got(&rx), [Key::Down, Key::Lock]);
        assert!(!s.on_key(0x20, true));
    }

    #[test]
    fn trigger_letter_is_swallowed() {
        let (mut s, _rx) = state(&[0x11, 0x44]);
        assert!(!s.on_key(0x11, true));
        assert!(s.on_key(0x44, true));
        assert!(s.on_key(0x44, false));
    }

    #[test]
    fn capture_reports_sorted_chord() {
        let (mut s, rx) = state(&[0x11, 0x5B]);
        s.capture = Some(vec![]);
        for k in [0x44, 0x5B, 0x11] {
            assert!(s.on_key(k, true));
        }
        s.on_key(0x44, false);
        assert_eq!(got(&rx), [Key::Captured(vec![0x11, 0x5B, 0x44])]);
        assert!(chord_ok(&[0x11, 0x5B]) && chord_ok(&[0x78]) && !chord_ok(&[0x41]) && !chord_ok(&[0x11]));
    }
}
