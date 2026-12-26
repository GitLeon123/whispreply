use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, fs};

const MAX_ENTRIES: usize = 2000;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// Unix time in seconds.
    pub time: i64,
    pub text: String,
    pub raw: String,
    pub app: String,
    pub seconds: f32,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct History {
    pub entries: Vec<Entry>,
    /// Totals survive deleting or trimming entries.
    pub total_words: u64,
    pub total_seconds: f64,
}

impl History {
    pub fn load() -> Self {
        fs::read(crate::settings::config_dir().join("history.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = crate::settings::config_dir().join("history.json");
        if let Err(e) = crate::settings::write_atomic(&path, &serde_json::to_vec(self).unwrap()) {
            crate::log(&format!("saving history failed: {e}"));
        }
    }

    pub fn add(&mut self, e: Entry) {
        self.total_words += e.text.split_whitespace().count() as u64;
        self.total_seconds += e.seconds as f64;
        self.entries.push(e);
        if self.entries.len() > MAX_ENTRIES {
            let n = self.entries.len() - MAX_ENTRIES;
            self.entries.drain(..n);
        }
        self.save();
    }

    pub fn wpm(&self) -> u32 {
        if self.total_seconds < 1.0 { 0 } else { (self.total_words as f64 * 60.0 / self.total_seconds).round() as u32 }
    }

    /// Consecutive days with a dictation, counting back from today (or yesterday).
    pub fn streak(&self, today: i64) -> u32 {
        let days: BTreeSet<i64> = self.entries.iter().map(|e| local_day(e.time)).collect();
        let mut d = if days.contains(&today) { today } else { today - 1 };
        let mut n = 0;
        while days.contains(&d) {
            n += 1;
            d -= 1;
        }
        n
    }
}

pub fn local_day(unix: i64) -> i64 {
    use chrono::{Datelike, TimeZone};
    chrono::Local.timestamp_opt(unix, 0).single().map_or(0, |t| t.date_naive().num_days_from_ce() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streak_counts_back_and_tolerates_today_missing() {
        let day = 86_400;
        let now = 1_790_000_000;
        let mk = |t| Entry { time: t, text: "a b".into(), raw: String::new(), app: String::new(), seconds: 1.0 };
        let mut h = History::default();
        h.entries = vec![mk(now - 4 * day), mk(now - 2 * day), mk(now - day)];
        assert_eq!(h.streak(local_day(now)), 2);
        h.entries.push(mk(now));
        assert_eq!(h.streak(local_day(now)), 3);
        assert_eq!(History::default().streak(5), 0);
    }
}
