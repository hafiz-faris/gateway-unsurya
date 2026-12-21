use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct TelegramGetUpdatesResponse {
    pub ok: bool,
    pub result: Vec<TelegramUpdate>,
}

#[derive(Deserialize)]
pub struct TelegramUpdate {
    pub update_id: i64,
    pub message: Option<TelegramMessage>,
}

#[derive(Deserialize)]
pub struct TelegramMessage {
    pub chat: TelegramChat,
    pub from: Option<TelegramUser>,
    pub text: Option<String>,
}

#[derive(Deserialize)]
pub struct TelegramChat {
    pub id: i64,
}

#[derive(Deserialize)]
pub struct TelegramUser {
    pub id: i64,
    pub username: Option<String>,
}

