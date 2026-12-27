//! Numbers for the start page. Never contains dictated text.
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

/// Rounded mean for physical keyboards in Dhakal et al. (CHI 2018).
/// https://userinterfaces.aalto.fi/136Mkeystrokes/
pub const KEYBOARD_WPM: u32 = 52;

#[derive(Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stats {
    pub total_words: u64,
    pub total_seconds: f64,
    /// Consecutive days with a dictation, up to and including `last_day`.
    pub streak: u32,
    pub last_day: i64,
}

impl Stats {
    pub fn load() -> Self {
        Self::load_from(&crate::settings::config_dir())
    }

    fn load_from(dir: &Path) -> Self {
        let read = |name| fs::read(dir.join(name)).ok();
        read("stats.json")
            .and_then(|b| serde_json::from_slice(&b).ok())
            .or_else(|| read("history.json").and_then(|b| from_history(&b)))
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = crate::settings::config_dir().join("stats.json");
        if let Err(e) = crate::settings::write_atomic(&path, &serde_json::to_vec(self).unwrap()) {
            crate::log(&format!("saving stats failed: {e}"));
        }
    }

    pub fn add(&mut self, text: &str, seconds: f32, day: i64) {
        self.total_words += text.split_whitespace().count() as u64;
        self.total_seconds += seconds as f64;
        self.count_day(day);
    }

    fn count_day(&mut self, day: i64) {
        if day != self.last_day {
            self.streak = if day == self.last_day + 1 { self.streak + 1 } else { 1 };
            self.last_day = day;
        }
    }

    pub fn wpm(&self) -> i32 {
        if self.total_seconds <= 0.0 { 0 } else { (self.total_words as f64 * 60.0 / self.total_seconds).round() as i32 }
    }

    /// Compare the same final word count with the actual recording duration.
    pub fn typing_seconds(&self) -> Option<f64> {
        (self.total_words > 0 && self.total_seconds > 0.0)
            .then(|| self.total_words as f64 * 60.0 / KEYBOARD_WPM as f64)
    }

    pub fn saved_seconds(&self) -> Option<f64> {
        self.typing_seconds().map(|typing| (typing - self.total_seconds).max(0.0))
    }

    /// Still counts if there was no dictation yet today.
    pub fn streak(&self, today: i64) -> u32 {
        if self.last_day >= today - 1 { self.streak } else { 0 }
    }
}

/// Takes over the numbers from versions up to 1.1.0, which stored every dictation in history.json.
fn from_history(json: &[u8]) -> Option<Stats> {
    #[derive(Deserialize)]
    struct Entry {
        time: i64,
    }
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct History {
        entries: Vec<Entry>,
        total_words: u64,
        total_seconds: f64,
    }
    let h: History = serde_json::from_slice(json).ok()?;
    let mut s = Stats { total_words: h.total_words, total_seconds: h.total_seconds, ..Default::default() };
    for e in &h.entries {
        s.count_day(local_day(e.time));
    }
    Some(s)
}

pub fn today() -> i64 {
    local_day(chrono::Utc::now().timestamp())
}

fn local_day(unix: i64) -> i64 {
    use chrono::{Datelike, TimeZone};
    chrono::Local.timestamp_opt(unix, 0).single().map_or(0, |t| t.date_naive().num_days_from_ce() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_dictation_can_be_compared() {
        let mut s = Stats::default();
        s.add("Hallo", 0.75, 100);
        assert_eq!(s.wpm(), 80);
        assert!(s.saved_seconds().unwrap() > 0.0);
    }

    #[test]
    fn time_savings_use_recorded_seconds_and_never_go_negative() {
        let mut s = Stats::default();
        assert_eq!(s.saved_seconds(), None);
        s.total_words = 104;
        assert_eq!(s.saved_seconds(), None);
        s.total_seconds = 42.25;
        assert_eq!(s.typing_seconds(), Some(120.0));
        assert_eq!(s.saved_seconds(), Some(77.75));
        s.total_seconds = 150.0;
        assert_eq!(s.saved_seconds(), Some(0.0));
    }

    #[test]
    fn streak_counts_days_and_tolerates_today_missing() {
        let mut s = Stats::default();
        assert_eq!(s.streak(100), 0);
        for day in [96, 98, 99, 99] {
            s.add("a b", 1.0, day);
        }
        assert_eq!(s.streak(99), 2);
        assert_eq!(s.streak(100), 2);
        assert_eq!(s.streak(101), 0);
        s.add("a b", 1.0, 100);
        assert_eq!(s.streak(100), 3);
        assert_eq!((s.total_words, s.wpm()), (10, 120));
    }

    #[test]
    fn numbers_are_taken_over_without_text() {
        let (day, now) = (86_400, 1_790_000_000);
        let entry = |t: i64| format!(r#"{{"time":{t},"text":"geheim","raw":"geheim","app":"x.exe","seconds":2.0}}"#);
        let json = format!(r#"{{"entries":[{},{}],"total_words":500,"total_seconds":200.0}}"#, entry(now - day), entry(now));
        let s = from_history(json.as_bytes()).unwrap();
        assert_eq!((s.total_words, s.wpm(), s.streak(local_day(now))), (500, 150, 2));
        assert!(!serde_json::to_string(&s).unwrap().contains("geheim"));
    }
}
