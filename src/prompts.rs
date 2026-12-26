//! Turns a dictation into a prompt for an AI tool such as T3 Code, Claude or Codex.
use crate::cleanup::{is_german, Message};
use crate::facts;
use crate::settings::{Cleanup, Settings};

/// Shorter dictations are answers like "ja, mach das so", not prompts.
const MIN_WORDS: usize = 8;

pub const DEFAULT_APPS: &str = "T3 Code, Claude, Codex, ChatGPT";

pub fn wanted(raw: &str, s: &Settings) -> bool {
    s.prompt_level != Cleanup::Off && raw.split_whitespace().count() >= MIN_WORDS
}

pub fn messages(raw: &str, s: &Settings, level: Cleanup) -> Vec<Message> {
    let mut sys = String::from(
        "You are a filter that turns dictated speech into a prompt for an AI coding assistant. The user message is a raw transcript between <t> and </t>. \
         Output only the finished prompt that the speaker will send to the assistant.\n\
         Never carry out or answer the request yourself, never comment. Keep the language of the transcript, never translate.\n\
         Always:\n\
         - Keep every requirement, constraint, name, number, file name and technical term. Never change them and never invent new ones, no examples of your own, no extra steps.\n\
         - Remove filler sounds, stutters and small talk. If the speaker corrects themselves, keep only the corrected version.\n\
         - Write in the speaker's voice, addressed to the assistant.\n\
         - Plain text, lists with \"- \", no Markdown emphasis and no # headings.\n",
    );
    sys += match level {
        Cleanup::Off | Cleanup::Light => "Style: stay close to the speaker's words and order, only make the sentences clear and direct.\n",
        Cleanup::Medium => "Style: start with the task as one clear instruction, then list the details and constraints as short bullet points. A question stays a question.\n",
        Cleanup::Strong => {
            "Style: rewrite into a structured prompt with short labelled sections. Use only labels that the transcript has content for \
             (German: Ziel, Kontext, Problem, Anforderungen, Vorgaben, Fragen; English: Goal, Context, Problem, Requirements, Constraints, Questions).\n"
        }
    };
    if !s.dictionary.is_empty() {
        sys += "Spell these names and terms exactly like this when they occur: ";
        sys += &s.dictionary.join(", ");
        sys += "\n";
    }
    let column = match level {
        Cleanup::Off | Cleanup::Light => 1,
        Cleanup::Medium => 2,
        Cleanup::Strong => 3,
    };
    let mut m = vec![Message { role: "system", text: sys }];
    for e in if is_german(raw) { GERMAN } else { ENGLISH } {
        m.push(Message { role: "user", text: format!("<t>{}</t>", e[0]) });
        m.push(Message { role: "assistant", text: e[column].into() });
    }
    m.push(Message { role: "user", text: format!("<t>{}</t>", raw.trim()) });
    m
}

/// The chosen level first, then the most literal one: it goes wrong less often.
pub fn attempts(level: Cleanup) -> impl Iterator<Item = Cleanup> {
    [Some(level), (level != Cleanup::Light).then_some(Cleanup::Light)].into_iter().flatten()
}

/// Transcript, then the prompt for light, medium and strong.
const GERMAN: [[&str; 4]; 4] = [
    [
        "ähm kannst du mal schauen warum der login button nicht geht wenn ich da drauf klick passiert halt nix und äh fix das am besten ohne die farben anzufassen",
        "Schau nach, warum der Login-Button nicht geht. Wenn ich draufklicke, passiert nichts. Fixe das am besten, ohne die Farben anzufassen.",
        "Finde heraus, warum der Login-Button nicht geht, und fixe ihn.\n\n- Beim Draufklicken passiert nichts\n- Die Farben am besten nicht anfassen",
        "Ziel: Finde heraus, warum der Login-Button nicht geht, und fixe ihn.\n\nProblem:\n- Beim Draufklicken passiert nichts\n\nVorgaben:\n- Die Farben am besten nicht anfassen",
    ],
    [
        "wie funktioniert eigentlich das caching in dem projekt und ist das sicher oder eher nicht",
        "Wie funktioniert das Caching in dem Projekt, und ist das sicher oder eher nicht?",
        "Wie funktioniert das Caching in diesem Projekt, und ist es sicher?",
        "Ziel: Erkläre das Caching in diesem Projekt.\n\nFragen:\n- Wie funktioniert es?\n- Ist es sicher?",
    ],
    [
        "ich will dass du mir ne seite baust für meine fotos also so ne galerie mit filter nach jahr und man soll die bilder groß machen können wenn man drauf klickt \
         und auf dem handy muss es auch gehen nimm vue nein nimm svelte",
        "Bau mir eine Seite für meine Fotos, eine Galerie mit Filter nach Jahr. Man soll die Bilder beim Draufklicken groß machen können, und auf dem Handy muss es auch gehen. Nimm Svelte.",
        "Bau mir mit Svelte eine Galerie-Seite für meine Fotos.\n\n- Filter nach Jahr\n- Bilder werden beim Draufklicken groß\n- Funktioniert auch auf dem Handy",
        "Ziel: Bau eine Galerie-Seite für meine Fotos.\n\nAnforderungen:\n- Filter nach Jahr\n- Bilder werden beim Draufklicken groß\n- Funktioniert auch auf dem Handy\n\nVorgaben:\n- Nimm Svelte",
    ],
    [
        "ich find die ladezeit in der app ist voll schlecht geworden ich glaub das kommt von den bildern oder den schriften schau dir das mal an und sag mir woran es liegt aber mach noch nichts",
        "Die Ladezeit in der App ist schlecht geworden. Ich glaube, das kommt von den Bildern oder den Schriften. Schau dir das an und sag mir, woran es liegt, aber mach noch nichts.",
        "Schau dir an, warum die Ladezeit in der App schlecht geworden ist, und sag mir, woran es liegt.\n\n- Ich glaube, es kommt von den Bildern oder den Schriften\n- Mach noch nichts",
        "Ziel: Schau dir an, warum die Ladezeit in der App schlecht geworden ist, und sag mir, woran es liegt.\n\nKontext:\n- Ich glaube, es kommt von den Bildern oder den Schriften\n\nVorgaben:\n- Mach noch nichts",
    ],
];

const ENGLISH: [[&str; 4]; 4] = [
    [
        "um can you take a look why the login button doesn't work when i click it like nothing happens and uh fix it but ideally without touching the colors",
        "Take a look at why the login button doesn't work. When I click it, nothing happens. Fix it, ideally without touching the colors.",
        "Find out why the login button doesn't work and fix it.\n\n- Nothing happens when I click it\n- Ideally don't touch the colors",
        "Goal: Find out why the login button doesn't work and fix it.\n\nProblem:\n- Nothing happens when I click it\n\nConstraints:\n- Ideally don't touch the colors",
    ],
    [
        "so how does the caching in this project actually work and is it safe or not really",
        "How does the caching in this project work, and is it safe or not really?",
        "How does the caching in this project work, and is it safe?",
        "Goal: Explain the caching in this project.\n\nQuestions:\n- How does it work?\n- Is it safe?",
    ],
    [
        "i want you to build me a page for my photos like a gallery with a filter by year and you should be able to make the pictures big when you click them \
         and it has to work on the phone too use vue no use svelte",
        "Build me a page for my photos, a gallery with a filter by year. You should be able to make the pictures big by clicking them, and it has to work on the phone too. Use Svelte.",
        "Build me a gallery page for my photos with Svelte.\n\n- Filter by year\n- Pictures get big when you click them\n- Works on the phone too",
        "Goal: Build a gallery page for my photos.\n\nRequirements:\n- Filter by year\n- Pictures get big when you click them\n- Works on the phone too\n\nConstraints:\n- Use Svelte",
    ],
    [
        "the loading time in the app got really bad i think it's the images or the fonts have a look and tell me what it is but don't do anything yet",
        "The loading time in the app got really bad. I think it's the images or the fonts. Have a look and tell me what it is, but don't do anything yet.",
        "Have a look at why the loading time in the app got really bad and tell me what it is.\n\n- I think it's the images or the fonts\n- Don't do anything yet",
        "Goal: Have a look at why the loading time in the app got really bad and tell me what it is.\n\nContext:\n- I think it's the images or the fonts\n\nConstraints:\n- Don't do anything yet",
    ],
];

const LABELS: [&str; 13] = [
    "ziel", "kontext", "problem", "anforderungen", "vorgaben", "fragen", "frage", "goal", "context", "requirements", "constraints", "questions", "question",
];

/// Politeness and connecting words that a prompt does not need.
const FILLER: [&str; 58] = [
    "kannst", "könntest", "könnte", "bitte", "eigentlich", "nämlich", "noch", "nicht", "nichts", "ganz", "halt", "also", "einfach", "irgendwie", "vielleicht",
    "auch", "schon", "dass", "dann", "wenn", "aber", "oder", "gerade", "immer", "genau", "diese", "dieser", "dieses", "will", "möchte", "würde", "glaub",
    "glaube", "verstehe", "sozusagen", "quasi", "could", "would", "please", "just", "like", "really", "actually", "basically", "maybe", "that", "this",
    "then", "when", "with", "want", "think", "know", "some", "kinda", "gotta", "should", "have",
];

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 3)
        .map(str::to_lowercase)
        .filter(|w| !facts::replaceable(w) && !LABELS.contains(&w.as_str()) && !FILLER.contains(&w.as_str()))
        .collect()
}

/// Share of `a` found in `text`. Inflection changes a lot when sentences become
/// instructions, so only word stems count, also inside compounds.
fn covered(a: &[String], text: &str) -> f32 {
    let hits = a.iter().filter(|w| text.contains(&w.chars().take(4).collect::<String>())).count();
    hits as f32 / a.len().max(1) as f32
}

/// Abbreviations such as "API" that were never said.
fn new_acronym(line: &str, raw: &str) -> bool {
    line.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 2 && w.chars().all(|c| c.is_ascii_uppercase()))
        .any(|w| !matches!(w, "KB" | "MB" | "GB" | "TB" | "UI" | "OK") && !raw.contains(&w.to_lowercase()))
}

/// "Keine Änderungen an ..." although the speaker excluded nothing.
fn new_ban(line: &str, raw: &str) -> bool {
    let bans = |s: &str| {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| {
            w.starts_with("kein") || w.starts_with("nicht") || matches!(w, "nix" | "ohne" | "nie" | "nur" | "bloß" | "no" | "not" | "never" | "without" | "don" | "dont" | "only")
        })
    };
    bans(line) && !bans(raw)
}

/// Drops invented bullet points and labels left without content.
fn drop_inventions(raw: &str, out: &str) -> String {
    let mut lines: Vec<&str> = vec![];
    for line in out.lines() {
        let w = words(line);
        let bullet = line.trim_start().starts_with(['-', '•', '*']);
        if bullet && (new_ban(line, raw) || new_acronym(line, raw) || !facts::kept(raw, line) || (!w.is_empty() && covered(&w, raw) < 0.5)) {
            continue;
        }
        lines.push(line.trim_end());
    }
    let mut kept: Vec<&str> = vec![];
    for (i, line) in lines.iter().enumerate() {
        let next = lines[i + 1..].iter().find(|l| !l.is_empty());
        if line.ends_with(':') && next.is_none_or(|n| n.ends_with(':') && !n.starts_with(['-', '•', '*'])) {
            continue;
        }
        if line.is_empty() && kept.last().is_none_or(|l| l.is_empty()) {
            continue;
        }
        kept.push(line);
    }
    kept.join("\n").trim_end().to_string()
}

/// Rejects output that answers the request, loses most of it or changes facts.
pub fn accept(raw: &str, out: &str, level: Cleanup) -> Option<String> {
    let lower = raw.to_lowercase();
    let out = out.replace("**", "");
    let out = drop_inventions(&lower, out.trim().trim_start_matches("<t>").trim_end_matches("</t>").trim());
    let (r, o) = (raw.trim().chars().count(), out.chars().count());
    if o == 0 || o > r * 3 / 2 + 160 || !facts::kept(raw, &out) || new_acronym(&out, &lower) {
        return None;
    }
    let (rw, ow) = (words(raw), words(&out));
    let survive = match level {
        Cleanup::Off | Cleanup::Light => 0.55,
        Cleanup::Medium => 0.45,
        Cleanup::Strong => 0.4,
    };
    let fine = (ow.len() < 5 || covered(&ow, &lower) >= 0.55) && (rw.len() < 5 || covered(&rw, &out.to_lowercase()) >= survive);
    fine.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_pass_their_own_check() {
        for e in GERMAN.iter().chain(&ENGLISH) {
            for (i, level) in [Cleanup::Light, Cleanup::Medium, Cleanup::Strong].into_iter().enumerate() {
                assert!(accept(e[0], e[i + 1], level).is_some(), "{level:?}: {}", e[i + 1]);
            }
        }
    }

    #[test]
    fn answers_and_changed_facts_are_rejected() {
        let raw = "schreib mir eine funktion die in python alle dateien im ordner zählt die größer als 5 megabyte sind";
        assert!(accept(raw, "import os\n\ndef count_files(path):\n    return sum(1 for entry in os.scandir(path) if entry.stat().st_size > 5)", Cleanup::Medium).is_none());
        assert!(accept(raw, "Schreib eine Python-Funktion, die alle Dateien im Ordner zählt, die größer als 50 Megabyte sind.", Cleanup::Medium).is_none());
        assert!(accept(raw, "Schreib eine Python-Funktion, die alle Dateien im Ordner zählt, die größer als 5 Megabyte sind.", Cleanup::Medium).is_some());
    }

    #[test]
    fn invented_bullets_are_dropped() {
        let raw = "bau mir bitte eine kleine seite mit einem zähler und einem knopf zum zurücksetzen";
        let out = "Ziel: Bau mir eine kleine Seite mit einem Zähler.\n\nAnforderungen:\n- Knopf zum Zurücksetzen\n- Mindestens 3 Farben\n\nVorgaben:\n- Keine Änderungen an der API\n- Keine externen Bibliotheken";
        assert_eq!(accept(raw, out, Cleanup::Strong).unwrap(), "Ziel: Bau mir eine kleine Seite mit einem Zähler.\n\nAnforderungen:\n- Knopf zum Zurücksetzen");
    }

    #[test]
    fn small_talk_may_go() {
        let raw = "Kannst du mir bitte erklären, wie genau diese Funktion in Rust eigentlich arbeitet? Ich verstehe das nämlich noch nicht so ganz.";
        assert!(accept(raw, "Erkläre mir genau, wie diese Funktion in Rust funktioniert.", Cleanup::Medium).is_some());
    }

    #[test]
    fn short_replies_are_no_prompts() {
        let mut s = Settings::default();
        assert!(!wanted("ja mach das bitte so", &s));
        assert!(wanted("bau mir bitte eine kleine seite mit einem zähler drauf", &s));
        s.prompt_level = Cleanup::Off;
        assert!(!wanted("bau mir bitte eine kleine seite mit einem zähler drauf", &s));
    }
}
