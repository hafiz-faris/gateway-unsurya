use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct NineRouterRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<u32>,
}

#[derive(Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

#[derive(Deserialize)]
pub struct NineRouterResponse {
    pub choices: Option<Vec<NineRouterChoice>>,
}

#[derive(Deserialize)]
pub struct NineRouterChoice {
    pub message: Option<NineRouterChoiceMessage>,
}

#[derive(Deserialize)]
pub struct NineRouterChoiceMessage {
    pub content: Option<String>,
}
