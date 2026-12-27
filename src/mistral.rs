//! Mistral API: Voxtral for speech, a chat model for clean-up.
use crate::cleanup::Message;
use serde_json::{json, Value};
use std::time::Duration;

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    /// Value for `reasoning_effort`, empty = not supported by the model.
    effort: &'static str,
}

/// The `-latest` names still point to 3.0, so the version is spelled out.
pub const SPEECH: [Model; 2] = [
    Model { id: "voxtral-mini-transcribe-3-1", name: "Voxtral Mini 3.1", note: "Am schnellsten", effort: "" },
    Model { id: "voxtral-small-transcribe-3-1", name: "Voxtral Small 3.1", note: "Größeres Modell, etwas langsamer und teurer", effort: "" },
];

pub const TEXT: [Model; 5] = [
    Model { id: "mistral-small-latest", name: "Mistral Small 4", note: "Empfohlen", effort: "none" },
    Model { id: "ministral-14b-latest", name: "Ministral 3 14B", note: "Klein und schnell", effort: "" },
    Model { id: "mistral-5-nano", name: "Mistral 5 Nano", note: "Klein, denkt kurz nach", effort: "low" },
    Model { id: "mistral-5-flash", name: "Mistral 5 Flash", note: "Denkt kurz nach", effort: "low" },
    Model { id: "mistral-large-4-0", name: "Mistral Large 4", note: "Am größten, braucht oft mehrere Sekunden", effort: "low" },
];

/// Extra tokens for models that always think before they answer.
const THINKING: usize = 4000;

fn base() -> String {
    std::env::var("WHISPREPLY_MISTRAL_URL").unwrap_or_else(|_| "https://api.mistral.ai".into())
}

pub fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .provider(ureq::tls::TlsProvider::NativeTls)
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(timeout)
        .http_status_as_error(false)
        .user_agent("whispreply")
        .build()
        .into()
}

fn read(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
    let mut res = res.map_err(|e| {
        crate::log(&format!("mistral: {e}"));
        "Mistral ist nicht erreichbar".to_string()
    })?;
    let status = res.status().as_u16();
    let body = res.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        crate::log(&format!("mistral: HTTP {status}: {}", body.chars().take(400).collect::<String>()));
        return Err(match status {
            401 | 403 => "Mistral-API-Key ungültig".into(),
            402 => "Mistral-Guthaben aufgebraucht".into(),
            429 => "Mistral-Limit erreicht, bitte kurz warten".into(),
            _ => format!("Mistral-Fehler {status}"),
        });
    }
    serde_json::from_str(&body).map_err(|_| "Unerwartete Antwort von Mistral".into())
}

fn field(out: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    out.extend(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").bytes());
}

pub fn transcribe(key: &str, model: &str, wav: &[u8], lang: &str, words: &[String]) -> Result<String, String> {
    let b = "whispreply-7d1f0c9e4b8a4e5f";
    let mut body = Vec::with_capacity(wav.len() + 1024);
    field(&mut body, b, "model", model);
    if !lang.is_empty() {
        field(&mut body, b, "language", lang);
    }
    for w in words {
        field(&mut body, b, "context_bias", w);
    }
    body.extend(format!("--{b}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"dictation.wav\"\r\nContent-Type: audio/wav\r\n\r\n").bytes());
    body.extend(wav);
    body.extend(format!("\r\n--{b}--\r\n").bytes());

    let v = read(
        agent(Some(Duration::from_secs(90)))
            .post(format!("{}/v1/audio/transcriptions", base()))
            .header("Authorization", format!("Bearer {key}"))
            .header("Content-Type", format!("multipart/form-data; boundary={b}"))
            .send(&body[..]),
    )?;
    v["text"].as_str().map(str::to_string).ok_or_else(|| "Unerwartete Antwort von Mistral".into())
}

pub fn chat(key: &str, model: &str, msgs: &[Message], max_tokens: usize) -> Result<String, String> {
    let messages: Vec<Value> = msgs.iter().map(|m| json!({"role": m.role, "content": m.text})).collect();
    let mut body = json!({"model": model, "messages": messages, "max_tokens": max_tokens});
    // Mistral 5 answers any other temperature than its own with an error.
    if !model.starts_with("mistral-5") {
        body["temperature"] = 0.0.into();
    }
    let effort = TEXT.iter().find(|m| m.id == model).map_or("", |m| m.effort);
    if !effort.is_empty() {
        body["reasoning_effort"] = effort.into();
        if effort != "none" {
            body["max_tokens"] = (max_tokens + THINKING).into();
        }
    }
    let v = read(
        agent(Some(Duration::from_secs(30)))
            .post(format!("{}/v1/chat/completions", base()))
            .header("Authorization", format!("Bearer {key}"))
            .header("Content-Type", "application/json")
            .send(body.to_string().as_bytes()),
    )?;
    let choice = &v["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("Korrektur abgeschnitten".into());
    }
    answer(&choice["message"]["content"]).ok_or_else(|| "Unerwartete Antwort von Mistral".into())
}

/// Plain text, or a list of parts if the model was thinking.
fn answer(content: &Value) -> Option<String> {
    if let Some(t) = content.as_str() {
        return Some(t.into());
    }
    let text: String = content.as_array()?.iter().filter(|p| p["type"] == "text").filter_map(|p| p["text"].as_str()).collect();
    (!text.is_empty()).then_some(text)
}

/// Checks the key without using any quota.
pub fn check_key(key: &str) -> Result<(), String> {
    read(
        agent(Some(Duration::from_secs(15)))
            .get(format!("{}/v1/models", base()))
            .header("Authorization", format!("Bearer {key}"))
            .call(),
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_with_and_without_thinking() {
        assert_eq!(answer(&json!("Hallo.")).as_deref(), Some("Hallo."));
        let v = json!([{"type": "thinking", "thinking": [{"type": "text", "text": "Hm"}]}, {"type": "text", "text": "Hallo."}]);
        assert_eq!(answer(&v).as_deref(), Some("Hallo."));
        assert_eq!(answer(&json!(null)), None);
        assert_eq!(answer(&json!([{"type": "thinking", "thinking": []}])), None);
    }

    #[test]
    fn defaults_are_selectable() {
        let s = crate::settings::Settings::default();
        assert!(SPEECH.iter().any(|m| m.id == s.mistral_speech_model));
        assert!(TEXT.iter().any(|m| m.id == s.mistral_text_model));
    }
}
