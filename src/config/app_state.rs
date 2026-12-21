use mysql_async::Pool;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct AppState {
    pub redis_client: Option<redis::Client>,
    pub db_pool: Option<Pool>,
    pub http_client: reqwest::Client,
    pub router_9router_url: String,
    pub router_9router_api_key: Option<String>,
    pub router_9router_model: String,
    pub auth_sessions: Arc<RwLock<HashMap<String, AuthState>>>,
    pub dev_skip_auth: bool,
    pub enable_admin_code_prompt: bool,
}

#[derive(Clone, Debug)]
pub enum AuthState {
    AwaitNim,
    AwaitPassword { nim: String },
    Authenticated { nim: String, role: String },
}

#[derive(Debug, PartialEq)]
pub enum HybridIntent {
    AdminCode,
    Keuangan,
    Akademik,
    GeneralAi,
}
