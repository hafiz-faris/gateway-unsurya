use crate::modules::ai_gateway::model::{NineRouterRequest, ChatMessage, NineRouterResponse};

pub async fn call_9router_with_prompt(
    http_client: &reqwest::Client,
    router_9router_url: &str,
    api_key: Option<&str>,
    model: &str,
    system_prompt: &str,
    user_message: &str,
    max_tokens: Option<u32>,
) -> Result<String, String> {
    let payload = NineRouterRequest {
        model: model.to_string(),
        messages: vec![
            ChatMessage {
                role: "system",
                content: system_prompt.to_string(),
            },
            ChatMessage {
                role: "user",
                content: user_message.to_string(),
            },
        ],
        max_tokens,
    };

    let mut req = http_client.post(router_9router_url).json(&payload);
    if let Some(key) = api_key {
        req = req.bearer_auth(key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("request error: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        return Err(format!("status HTTP {status}: {err_body}"));
    }

    let parsed: NineRouterResponse = resp
        .json()
        .await
        .map_err(|e| format!("parse JSON error: {e}"))?;

    parsed
        .choices
        .and_then(|mut c| c.pop())
        .and_then(|choice| choice.message)
        .and_then(|msg| msg.content)
        .ok_or_else(|| "respons AI kosong".to_string())
}
