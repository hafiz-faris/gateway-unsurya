use axum::{extract::State, http::StatusCode, routing::{get, post}, Json, Router};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{info, warn};

#[derive(Clone)]
struct AppState {
    redis_client: Option<redis::Client>,
}

#[derive(Deserialize)]
struct IncomingRequest {
    channel: String,
    user_id: String,
    message: String,
}

#[derive(Serialize)]
struct GatewayResponse {
    status: &'static str,
    source: &'static str,
    user_id: String,
    reply: String,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let redis_url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string());
    let redis_client = match redis::Client::open(redis_url.as_str()) {
        Ok(client) => {
            info!("Redis client terinisialisasi: {redis_url}");
            Some(client)
        }
        Err(err) => {
            warn!("Redis client gagal diinisialisasi ({err}), berjalan tanpa Redis dulu");
            None
        }
    };

    let state = Arc::new(AppState { redis_client });

    let app = Router::new()
        .route("/health", get(health))
        .route("/v1/chat", post(handle_chat))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind("0.0.0.0:3000")
        .await
        .expect("Gagal bind ke port 3000");

    info!("Gateway Rust (Tokio + Axum) berjalan di http://127.0.0.1:3000");
    axum::serve(listener, app)
        .await
        .expect("Server berhenti dengan error");
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "status": "ok",
        "service": "gateway-unsurya"
    }))
}

async fn handle_chat(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<IncomingRequest>,
) -> Result<Json<GatewayResponse>, StatusCode> {
    let cache_key = format!("cache:{}:{}", payload.channel, payload.message.trim().to_lowercase());

    if let Some(client) = &state.redis_client {
        if let Ok(mut conn) = client.get_multiplexed_async_connection().await {
            let cached: Option<String> = redis::cmd("GET")
                .arg(&cache_key)
                .query_async(&mut conn)
                .await
                .unwrap_or(None);

            if let Some(cached_reply) = cached {
                return Ok(Json(GatewayResponse {
                    status: "ok",
                    source: "redis_cache_hit",
                    user_id: payload.user_id,
                    reply: cached_reply,
                }));
            }

            let _: Result<String, _> = redis::cmd("XADD")
                .arg("stream:requests")
                .arg("MAXLEN")
                .arg("~")
                .arg(50000)
                .arg("*")
                .arg("channel")
                .arg(&payload.channel)
                .arg("user_id")
                .arg(&payload.user_id)
                .arg("message")
                .arg(&payload.message)
                .query_async(&mut conn)
                .await;
        }
    }

    Ok(Json(GatewayResponse {
        status: "queued",
        source: "cache_miss_to_redis_stream",
        user_id: payload.user_id,
        reply: format!("Permintaan '{}' sedang diproses", payload.message),
    }))
}
