//! Mistral API: Voxtral for speech, a chat model for clean-up.
use crate::cleanup::Message;
use serde_json::{json, Value};
use std::time::Duration;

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

/// The API only takes single terms without spaces or commas, at most 100.
fn bias_terms(words: &[String]) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for t in words.iter().flat_map(|w| w.split(|c: char| c.is_whitespace() || c == ',')).filter(|t| !t.is_empty()) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out.truncate(100);
    out
}

pub fn transcribe(key: &str, model: &str, wav: &[u8], lang: &str, words: &[String]) -> Result<String, String> {
    let b = "whispreply-7d1f0c9e4b8a4e5f";
    let mut body = Vec::with_capacity(wav.len() + 1024);
    field(&mut body, b, "model", model);
    if !lang.is_empty() {
        field(&mut body, b, "language", lang);
    }
    for w in bias_terms(words) {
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
    let body = json!({"model": model, "messages": messages, "temperature": 0.0, "max_tokens": max_tokens}).to_string();
    let v = read(
        agent(Some(Duration::from_secs(30)))
            .post(format!("{}/v1/chat/completions", base()))
            .header("Authorization", format!("Bearer {key}"))
            .header("Content-Type", "application/json")
            .send(body.as_bytes()),
    )?;
    let choice = &v["choices"][0];
    if choice["finish_reason"] == "length" {
        return Err("Korrektur abgeschnitten".into());
    }
    choice["message"]["content"].as_str().map(str::to_string).ok_or_else(|| "Unerwartete Antwort von Mistral".into())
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
    #[test]
    fn bias_terms_are_single_words() {
        let w = ["Anna Berger".to_string(), "Voxtral".into(), "Berger, Karl".into()];
        assert_eq!(super::bias_terms(&w), ["Anna", "Berger", "Voxtral", "Karl"]);
    }
}
