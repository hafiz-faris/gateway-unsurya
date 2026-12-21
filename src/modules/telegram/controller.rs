use crate::modules::telegram::model::*;
use crate::*;
use std::sync::Arc;
use std::collections::HashMap;
use std::time::Duration;
use tracing::{info, warn, error};
use redis::AsyncCommands;
pub async fn run_telegram_poller(state: Arc<AppState>, bot_token: String) {
    let mut offset: Option<i64> = None;
    let clean_token: String = bot_token.chars().filter(|c| !c.is_whitespace()).collect();
    if clean_token.is_empty() {
        warn!("TELEGRAM_BOT_TOKEN kosong setelah dibersihkan; poller Telegram dihentikan");
        return;
    }

    let base_url = format!("https://api.telegram.org/bot{clean_token}/getUpdates");

    info!("Telegram poller siap melakukan polling ke Telegram API");

    loop {
        let request_url = match offset {
            Some(next_offset) => format!("{base_url}?timeout=10&offset={next_offset}"),
            None => format!("{base_url}?timeout=10"),
        };

        let resp = match state.http_client.get(&request_url).send().await {
            Ok(r) => r,
            Err(err) => {
                let mut chain = format!("{err}");
                let mut src = std::error::Error::source(&err);
                while let Some(s) = src {
                    chain.push_str(&format!(" -> {s}"));
                    src = std::error::Error::source(s);
                }
                warn!("Telegram getUpdates error: {chain}");
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };

        let parsed: TelegramGetUpdatesResponse = match resp.json().await {
            Ok(p) => p,
            Err(err) => {
                warn!("Gagal parse respons Telegram: {err}");
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            }
        };

        if !parsed.ok {
            warn!("Telegram API mengembalikan ok=false");
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }

        for update in parsed.result {
            offset = Some(update.update_id + 1);

            let Some(msg) = update.message else {
                continue;
            };
            let Some(text) = msg.text else {
                continue;
            };

            let trimmed = text.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }

            let user_id = msg
                .from
                .map(|u| {
                    u.username
                        .map(|uname| format!("@{uname}"))
                        .unwrap_or_else(|| u.id.to_string())
                })
                .unwrap_or_else(|| msg.chat.id.to_string());

            let chat_id = msg.chat.id;
            let state_clone = state.clone();
            let token_clone = clean_token.clone();

            tokio::spawn(async move {
                info!("Pesan Telegram dari {user_id} (chat_id={chat_id}): {trimmed}");
                let req = IncomingRequest {
                    channel: "telegram".to_string(),
                    user_id,
                    message: trimmed,
                    chat_id: Some(chat_id),
                };

                let gateway_resp = process_chat_request(&state_clone, req).await;
                if gateway_resp.source == "redis_cache_hit"
                    || gateway_resp.source == "direct_without_redis"
                {
                    if let Err(err) = send_telegram_message(
                        &state_clone.http_client,
                        &token_clone,
                        chat_id,
                        &gateway_resp.reply,
                    )
                    .await
                    {
                        error!("Gagal kirim balasan ke chat_id={chat_id}: {err}");
                    } else {
                        info!("Balasan terkirim ke chat_id={chat_id}");
                    }
                }
            });
        }
    }
}

async fn send_telegram_message(
    http_client: &reqwest::Client,
    bot_token: &str,
    chat_id: i64,
    text: &str,
) -> Result<(), String> {
    let clean_token: String = bot_token.chars().filter(|c| !c.is_whitespace()).collect();
    let url = format!("https://api.telegram.org/bot{clean_token}/sendMessage");
    let body = serde_json::json!({
        "chat_id": chat_id,
        "text": text
    });

    let resp = http_client
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("gagal kirim ke Telegram: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        let err_body = resp.text().await.unwrap_or_default();
        return Err(format!("status HTTP Telegram {status}: {err_body}"));
    }

    Ok(())
}

pub async fn run_stream_worker(
    client: redis::Client,
    db_pool: Option<Pool>,
    http_client: reqwest::Client,
    router_9router_url: String,
    router_9router_api_key: Option<String>,
    router_9router_model: String,
    telegram_bot_token: Option<String>,
    auth_sessions: Arc<RwLock<HashMap<String, AuthState>>>,
    dev_skip_auth: bool,
    enable_admin_code_prompt: bool,
) {
    let stream_key = "stream:requests";
    let group_name = "group:workers";
    let consumer_name = "worker-1";

    loop {
        let mut conn = match client.get_multiplexed_async_connection().await {
            Ok(c) => c,
            Err(err) => {
                warn!("Worker gagal konek Redis: {err}. Coba lagi 3 detik...");
                tokio::time::sleep(Duration::from_secs(3)).await;
                continue;
            }
        };

        let _: Result<String, _> = redis::cmd("XGROUP")
            .arg("CREATE")
            .arg(stream_key)
            .arg(group_name)
            .arg("0")
            .arg("MKSTREAM")
            .query_async(&mut conn)
            .await;

        let read_result: Result<redis::Value, _> = redis::cmd("XREADGROUP")
            .arg("GROUP")
            .arg(group_name)
            .arg(consumer_name)
            .arg("COUNT")
            .arg(10)
            .arg("BLOCK")
            .arg(2000)
            .arg("STREAMS")
            .arg(stream_key)
            .arg(">")
            .query_async(&mut conn)
            .await;

        let Ok(value) = read_result else {
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };

        let entries = parse_stream_entries(value);
        for (entry_id, fields) in entries {
            let channel = fields
                .get("channel")
                .cloned()
                .unwrap_or_else(|| "unknown".to_string());
            let user_id = fields
                .get("user_id")
                .cloned()
                .unwrap_or_else(|| "unknown".to_string());
            let chat_id_opt = fields
                .get("chat_id")
                .and_then(|s| s.parse::<i64>().ok());
            let message = fields.get("message").cloned().unwrap_or_default();

            let reply = route_and_process(
                db_pool.as_ref(),
                &http_client,
                &router_9router_url,
                router_9router_api_key.as_deref(),
                &router_9router_model,
                &user_id,
                &message,
                &auth_sessions,
                dev_skip_auth,
                enable_admin_code_prompt,
            )
            .await;

            let cache_key = build_cache_key(&channel, &message);
            let _: Result<String, _> = redis::cmd("SET")
                .arg(&cache_key)
                .arg(&reply)
                .arg("EX")
                .arg(300)
                .query_async(&mut conn)
                .await;

            if channel == "telegram" {
                if let (Some(token), Some(chat_id)) = (&telegram_bot_token, chat_id_opt) {
                    if let Err(err) =
                        send_telegram_message(&http_client, token, chat_id, &reply).await
                    {
                        error!("Gagal mengirim balasan Telegram ke chat {chat_id}: {err}");
                    }
                }
            }

            let _: Result<i64, _> = redis::cmd("XACK")
                .arg(stream_key)
                .arg(group_name)
                .arg(&entry_id)
                .query_async(&mut conn)
                .await;

            info!("Selesai memproses entry {entry_id} untuk user {user_id}");
        }
    }
}

