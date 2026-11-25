//! One request per process. The native TIP never runs HTTP or model inference
//! on the application's TSF thread. stdin/stdout are private inherited pipes.
#[path = "../../src/ollama.rs"]
mod ollama;

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

#[derive(Deserialize)]
struct Request {
    version: u32,
    id: u64,
    text: String,
    #[serde(default = "default_model")]
    model: String,
    /// Load the model only (no text, no output needed).
    #[serde(default)]
    warmup: bool,
    /// "en" (default, Chinese draft -> English) or "zh" (selected text -> Chinese).
    #[serde(default)]
    target: String,
}

fn default_model() -> String {
    "kaelri/hy-mt2:1.8b-q4_K_M".into()
}

#[derive(Serialize)]
struct Response {
    version: u32,
    id: u64,
    translation: Option<String>,
    error: Option<String>,
}

fn run() -> Result<Response, String> {
    let mut input = Vec::new();
    std::io::stdin()
        .take(65537)
        .read_to_end(&mut input)
        .map_err(|e| e.to_string())?;
    if input.len() > 65536 {
        return Err("request too large".into());
    }
    let request: Request = serde_json::from_slice(&input).map_err(|_| "invalid request JSON")?;
    if request.version != 1 {
        return Err("unsupported protocol version".into());
    }
    let result = if request.warmup {
        ollama::warm_up(ollama::DEFAULT_ENDPOINT, &request.model).map(|()| String::new())
    } else {
        ollama::translate_to(
            ollama::DEFAULT_ENDPOINT,
            &request.model,
            &request.text,
            ollama::Target::from_code(&request.target),
        )
    };
    let (translation, error) = match result {
        Ok(text) => (Some(text), None),
        Err(error) => (None, Some(error)),
    };
    Ok(Response {
        version: 1,
        id: request.id,
        translation,
        error,
    })
}

fn main() {
    let response = run().unwrap_or_else(|error| Response {
        version: 1,
        id: 0,
        translation: None,
        error: Some(error),
    });
    if let Ok(bytes) = serde_json::to_vec(&response) {
        let _ = std::io::stdout().write_all(&bytes);
    }
}
