use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy)]
pub enum AiProvider {
    Gemini,
}

#[derive(Debug, Serialize)]
pub struct OutgoingPrompt {
    #[serde(rename = "type")]
    pub msg_type: &'static str,
    pub id: u64,
    pub text: String,
}

#[derive(Debug, Deserialize)]
pub struct IncomingMessage {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[allow(dead_code)]
    pub id: Option<u64>,
    pub browser: Option<String>,
    pub text: Option<String>,
    pub message: Option<String>,
}

pub trait AiAdapter {
    fn name(&self) -> &'static str;
    fn url(&self) -> &'static str;
    fn format_prompt(&self, id: u64, text: String) -> OutgoingPrompt {
        OutgoingPrompt {
            msg_type: "prompt",
            id,
            text,
        }
    }
}

pub struct GeminiAdapter;

impl AiAdapter for GeminiAdapter {
    fn name(&self) -> &'static str {
        "Gemini"
    }

    fn url(&self) -> &'static str {
        "https://gemini.google.com/app"
    }
}

pub struct AiAdapterFactory;

impl AiAdapterFactory {
    pub fn create(provider: AiProvider) -> Box<dyn AiAdapter> {
        match provider {
            AiProvider::Gemini => Box::new(GeminiAdapter),
        }
    }
}