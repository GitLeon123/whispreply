//! Guards against a language model changing numbers, weekdays or dates while it cleans up.
use std::collections::HashSet;

/// True if every number and date word in `out` was really dictated in `raw`.
/// Leaving something out is fine, that is how self-corrections work.
pub fn kept(raw: &str, out: &str) -> bool {
    let raw = raw.to_lowercase();
    let out = out.to_lowercase();
    if DATES.iter().any(|d| tokens(&out).any(|t| t == *d) && !raw.contains(d)) {
        return false;
    }

    let (raw_half, raw_plain) = half_hours(&raw);
    let (out_half, out_plain) = half_hours(&out);
    if !out_half.is_subset(&raw_half) || out_plain.iter().any(|n| raw_half.contains(n) && !raw_plain.contains(n)) {
        return false;
    }

    let mut said: HashSet<u64> = HashSet::new();
    for run in runs(&raw) {
        for i in 0..run.len() {
            for j in i..run.len() {
                said.extend(fold(&run[i..=j]));
            }
        }
    }
    if tokens(&raw).any(|t| t.starts_with("ein") || t.starts_with("erst") || matches!(t, "one" | "a" | "an" | "first")) {
        said.insert(1);
    }

    let glued: String = tokens(&raw).collect();
    let mut body = String::new();
    for line in out.lines() {
        body += strip_marker(line.trim_start());
        body.push('\n');
    }
    // "v3", "10k", "4070ti"
    let mixed = |t: &str| t.contains(|c: char| c.is_ascii_digit()) && t.parse::<u64>().is_err();
    if tokens(&body).any(|t| mixed(t) && !glued.contains(t)) {
        return false;
    }
    runs(&body).iter().all(|run| {
        (0..run.len()).all(|k| {
            // the number itself, or a longer one it is part of ("1.500")
            (0..=k).any(|i| (k..run.len()).any(|j| fold(&run[i..=j]).iter().any(|v| said.contains(v))))
        })
    })
}

/// A number, a date word or a word that announces a correction: may disappear when the speaker changes their mind.
pub fn replaceable(w: &str) -> bool {
    word(w).is_some() || DATES.contains(&w) || w.parse::<u64>().is_ok() || matches!(w, "nein" | "warte" | "doch" | "sorry" | "wait" | "actually" | "meine" | "mean")
}

/// Numbers after "halb" ("halb acht" is 7:30) and all others.
fn half_hours(s: &str) -> (HashSet<u64>, HashSet<u64>) {
    let (mut half, mut plain) = (HashSet::new(), HashSet::new());
    let mut after = false;
    for t in tokens(s) {
        if let Some(n) = t.parse().ok().or_else(|| word(t)) {
            if after { half.insert(n) } else { plain.insert(n) };
        }
        after = t == "halb";
    }
    (half, plain)
}

const DATES: [&str; 44] = [
    "montag", "dienstag", "mittwoch", "donnerstag", "freitag", "samstag", "sonntag", "januar", "jänner", "februar", "märz", "april", "mai", "juni",
    "juli", "august", "september", "oktober", "november", "dezember", "heute", "gestern", "morgen", "übermorgen", "monday", "tuesday", "wednesday",
    "thursday", "friday", "saturday", "sunday", "january", "february", "march", "may", "june", "july", "october", "december", "today", "tomorrow",
    "yesterday", "tonight", "vorgestern",
];

fn tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|t| !t.is_empty())
}

/// Removes a list number such as "2. ".
fn strip_marker(line: &str) -> &str {
    let rest = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let digits = line.len() - rest.len();
    match rest.strip_prefix(['.', ')']) {
        Some(r) if (1..=2).contains(&digits) && r.starts_with(' ') => r,
        _ => line,
    }
}

/// Neighbouring numbers, each with its value and the digits it was written with.
fn runs(s: &str) -> Vec<Vec<(u64, String)>> {
    let mut out = vec![vec![]];
    for t in tokens(s) {
        match t.parse().ok().or_else(|| word(t)) {
            Some(v) => out.last_mut().unwrap().push((v, if t.contains(|c: char| c.is_ascii_digit()) { t.to_string() } else { v.to_string() })),
            None if !out.last().unwrap().is_empty() => out.push(vec![]),
            None => {}
        }
    }
    out
}

/// Values that neighbouring numbers can stand for: "twenty five", "1.500", "0664 123".
fn fold(run: &[(u64, String)]) -> Vec<u64> {
    let mut v = run[0].0;
    let mut valid = true;
    for (n, digits) in &run[1..] {
        let size = 10u64.saturating_pow(n.checked_ilog10().unwrap_or(0) + 1);
        v = match n {
            100 | 1000 | 1_000_000 => v.saturating_mul(*n),
            _ if *n > 0 && v > 0 && v % size == 0 => v.saturating_add(*n),
            _ if digits.len() == 3 => v.saturating_mul(1000).saturating_add(*n),
            _ => {
                valid = false;
                v
            }
        };
    }
    let glued = run.iter().map(|r| r.1.as_str()).collect::<String>().parse().ok();
    valid.then_some(v).into_iter().chain(glued.filter(|_| run.len() > 1)).collect()
}

/// German and English number words, also ordinals. "ein" and "one" are left out, they are mostly articles.
fn word(w: &str) -> Option<u64> {
    const BASE: [(&str, u64); 78] = [
        ("null", 0), ("zwei", 2), ("zwo", 2), ("drei", 3), ("vier", 4), ("fünf", 5), ("sechs", 6), ("sieben", 7), ("acht", 8), ("neun", 9),
        ("zehn", 10), ("elf", 11), ("zwölf", 12), ("dreizehn", 13), ("vierzehn", 14), ("fünfzehn", 15), ("sechzehn", 16), ("siebzehn", 17),
        ("achtzehn", 18), ("neunzehn", 19), ("zwanzig", 20), ("dreißig", 30), ("dreissig", 30), ("vierzig", 40), ("fünfzig", 50), ("sechzig", 60),
        ("siebzig", 70), ("achtzig", 80), ("neunzig", 90), ("hundert", 100), ("tausend", 1000), ("million", 1_000_000), ("millionen", 1_000_000),
        ("drit", 3), ("sieb", 7), ("ach", 8), // stems of dritte, siebte, achte
        ("zero", 0), ("two", 2), ("three", 3), ("four", 4), ("five", 5), ("six", 6), ("seven", 7), ("eight", 8), ("nine", 9), ("ten", 10),
        ("eleven", 11), ("twelve", 12), ("thirteen", 13), ("fourteen", 14), ("fifteen", 15), ("sixteen", 16), ("seventeen", 17), ("eighteen", 18),
        ("nineteen", 19), ("twenty", 20), ("thirty", 30), ("forty", 40), ("fifty", 50), ("sixty", 60), ("seventy", 70), ("eighty", 80), ("ninety", 90),
        ("hundred", 100), ("thousand", 1000), ("second", 2), ("third", 3), ("fourth", 4), ("fifth", 5), ("sixth", 6), ("seventh", 7), ("eighth", 8),
        ("ninth", 9), ("tenth", 10), ("eleventh", 11), ("twelfth", 12), ("twentieth", 20), ("thirtieth", 30),
    ];
    let cardinal = |w: &str| -> Option<u64> { BASE.iter().find(|b| b.0 == w && !matches!(w, "drit" | "sieb" | "ach")).map(|b| b.1).or_else(|| compound(w)) };
    cardinal(w).or_else(|| {
        ["stens", "sten", "ster", "stes", "stem", "ste", "tens", "ten", "ter", "tes", "tem", "te"]
            .iter()
            .filter_map(|e| w.strip_suffix(e))
            .find_map(|s| BASE.iter().find(|b| b.0 == s).map(|b| b.1).or_else(|| compound(s)))
    })
}

/// "zweitausendsechsundzwanzig"
fn compound(w: &str) -> Option<u64> {
    for (name, size) in [("tausend", 1000), ("hundert", 100)] {
        if let Some((a, b)) = w.split_once(name) {
            let part = |s: &str, empty| if s.is_empty() { Some(empty) } else if s == "ein" || s == "eins" { Some(1) } else { word(s) };
            return Some(part(a, 1)? * size + part(b.strip_prefix("und").unwrap_or(b), 0)?);
        }
    }
    let (a, b) = w.split_once("und")?;
    let (a, b) = (if a == "ein" { 1 } else { word(a)? }, word(b)?);
    (a < 10 && b >= 20 && b < 100).then_some(a + b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_words() {
        for (w, n) in [
            ("zwei", 2), ("dritten", 3), ("siebte", 7), ("achten", 8), ("zwanzigsten", 20), ("fünfundzwanzig", 25), ("einundzwanzigste", 21),
            ("hundertfünfzig", 150), ("zweitausendsechsundzwanzig", 2026), ("sixth", 6), ("zweitens", 2),
        ] {
            assert_eq!(word(w), Some(n), "{w}");
        }
        for w in ["hund", "und", "wunder", "bitte", "leute", "gesund", "stunde", "sachen", "ein"] {
            assert_eq!(word(w), None, "{w}");
        }
    }

    #[test]
    fn changed_facts_are_noticed() {
        assert!(!kept("morgens um zwei können wir uns treffen", "Morgens um drei können wir uns treffen."));
        assert!(!kept("das kostet 1500 euro", "Das kostet 1.600 Euro."));
        assert!(!kept("wir sehen uns am montag", "Wir sehen uns am Dienstag."));
        assert!(!kept("treffen wir uns um halb acht", "Treffen wir uns um acht Uhr halb?"));
        assert!(!kept("treffen wir uns um halb acht", "Treffen wir uns um acht?"));
        assert!(kept("um halb acht oder um acht", "Um halb 8 oder um 8?"));
        assert!(!kept("we need two people", "We need 3 people."));
        assert!(!kept("die rtx 4070 ti", "Die RTX 4080Ti."));
    }

    #[test]
    fn other_spellings_are_fine() {
        for (raw, out) in [
            ("um zwei nein um drei", "Um 3."),
            ("das kostet 1500 euro", "Das kostet 1.500 Euro."),
            ("tausendfünfhundert euro", "1.500 Euro"),
            ("about twenty five people", "About 25 people."),
            ("two thousand twenty six", "2026"),
            ("der einundzwanzigste mai", "Der 21. Mai"),
            ("ich brauche milch brot und eier", "Ich brauche:\n1. Milch\n2. Brot\n3. Eier"),
            ("ruf 0664 123 456 an", "Ruf 0664123456 an."),
            ("version eins punkt fünf", "Version 1.5"),
            ("um 14 uhr 30", "Um 14:30 Uhr"),
            ("montagabend passt", "Montag Abend passt."),
            ("die rtx 4070 ti", "Die RTX 4070Ti."),
        ] {
            assert!(kept(raw, out), "{raw} -> {out}");
        }
    }
}
