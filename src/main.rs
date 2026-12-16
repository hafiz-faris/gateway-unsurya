use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use mysql_async::{params, prelude::*, Pool};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::sync::RwLock;
use tracing::{error, info, warn};

#[derive(Clone)]
struct AppState {
    redis_client: Option<redis::Client>,
    db_pool: Option<Pool>,
    http_client: reqwest::Client,
    router_9router_url: String,
    router_9router_api_key: Option<String>,
    router_9router_model: String,
    auth_sessions: Arc<RwLock<HashMap<String, AuthState>>>,
    dev_skip_auth: bool,
    enable_admin_code_prompt: bool,
}

#[derive(Clone, Debug)]
enum AuthState {
    AwaitNim,
    AwaitPassword { nim: String },
    Authenticated { nim: String, role: String },
}

#[derive(Deserialize)]
struct IncomingRequest {
    channel: String,
    user_id: String,
    message: String,
    #[serde(default)]
    chat_id: Option<i64>,
}

#[derive(Serialize)]
struct GatewayResponse {
    status: &'static str,
    source: &'static str,
    user_id: String,
    reply: String,
}

#[derive(Serialize)]
struct NineRouterRequest {
    model: String,
    messages: Vec<ChatMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
}

#[derive(Serialize)]
struct ChatMessage {
    role: &'static str,
    content: String,
}

#[derive(Deserialize)]
struct NineRouterResponse {
    choices: Option<Vec<NineRouterChoice>>,
}

#[derive(Deserialize)]
struct NineRouterChoice {
    message: Option<NineRouterChoiceMessage>,
}

#[derive(Deserialize)]
struct NineRouterChoiceMessage {
    content: Option<String>,
}

#[derive(Deserialize)]
struct TelegramGetUpdatesResponse {
    ok: bool,
    result: Vec<TelegramUpdate>,
}

#[derive(Deserialize)]
struct TelegramUpdate {
    update_id: i64,
    message: Option<TelegramMessage>,
}

#[derive(Deserialize)]
struct TelegramMessage {
    chat: TelegramChat,
    from: Option<TelegramUser>,
    text: Option<String>,
}

#[derive(Deserialize)]
struct TelegramChat {
    id: i64,
}

#[derive(Deserialize)]
struct TelegramUser {
    id: i64,
    username: Option<String>,
}

#[derive(Debug, PartialEq)]
enum HybridIntent {
    AdminCode,
    Keuangan,
    Akademik,
    GeneralAi,
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt::init();

    let redis_disabled = std::env::var("DISABLE_REDIS")
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let dev_skip_auth = std::env::var("DEV_SKIP_AUTH")
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);
    let enable_admin_code_prompt = std::env::var("ENABLE_ADMIN_CODE_PROMPT")
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false);

    let redis_url =
        std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_string());
    let database_url = std::env::var("DATABASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let router_9router_url = std::env::var("ROUTER_9ROUTER_URL").unwrap_or_else(|_| {
        "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions".to_string()
    });
    let router_9router_api_key = std::env::var("ROUTER_9ROUTER_API_KEY")
        .ok()
        .filter(|s| !s.trim().is_empty());
    let router_9router_model = std::env::var("ROUTER_9ROUTER_MODEL")
        .unwrap_or_else(|_| "gemini-3.5-flash-lite".to_string());
    let telegram_bot_token = std::env::var("TELEGRAM_BOT_TOKEN").ok();

    let redis_client = if redis_disabled {
        info!("DISABLE_REDIS aktif; berjalan dalam mode direct tanpa Redis");
        None
    } else {
        match redis::Client::open(redis_url.as_str()) {
            Ok(client) => {
                info!("Redis client terinisialisasi: {redis_url}");
                Some(client)
            }
            Err(err) => {
                warn!("Redis client gagal diinisialisasi ({err}), berjalan tanpa Redis dulu");
                None
            }
        }
    };

    let db_pool = match database_url {
        Some(url) => match Pool::from_url(url.as_str()) {
            Ok(pool) => {
                info!("MySQL pool terinisialisasi untuk DATABASE_URL");
                Some(pool)
            }
            Err(err) => {
                warn!("Gagal membuat MySQL pool ({err}), pakai mode fallback");
                None
            }
        },
        None => {
            warn!("DATABASE_URL belum diset; pakai mode fallback");
            None
        }
    };

    let http_client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap_or_else(|err| {
            warn!("Client::builder gagal ({err}), fallback ke Client::new()");
            reqwest::Client::new()
        });

    let auth_sessions = Arc::new(RwLock::new(HashMap::new()));

    let state = Arc::new(AppState {
        redis_client: redis_client.clone(),
        db_pool: db_pool.clone(),
        http_client: http_client.clone(),
        router_9router_url: router_9router_url.clone(),
        router_9router_api_key: router_9router_api_key.clone(),
        router_9router_model: router_9router_model.clone(),
        auth_sessions: auth_sessions.clone(),
        dev_skip_auth,
        enable_admin_code_prompt,
    });

    if let Some(client) = redis_client.clone() {
        tokio::spawn(run_stream_worker(
            client,
            db_pool.clone(),
            http_client.clone(),
            router_9router_url.clone(),
            router_9router_api_key.clone(),
            router_9router_model.clone(),
            telegram_bot_token.clone(),
            auth_sessions.clone(),
            dev_skip_auth,
            enable_admin_code_prompt,
        ));
    }

    if let Some(token) = telegram_bot_token {
        info!("Telegram bot poller aktif");
        tokio::spawn(run_telegram_poller(state.clone(), token));
    } else {
        info!("TELEGRAM_BOT_TOKEN belum diset; poller Telegram dilewati");
    }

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

fn build_cache_key(channel: &str, message: &str) -> String {
    format!(
        "cache:{}:{}",
        channel.trim().to_lowercase(),
        message.trim().to_lowercase()
    )
}

fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn extract_nim_candidate(message: &str) -> Option<String> {
    for token in message.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.len() >= 8 && token.chars().all(|c| c.is_ascii_digit()) {
            return Some(token.to_string());
        }
    }
    None
}

async fn find_mahasiswa_by_nim(
    pool: &Pool,
    nim: &str,
) -> Result<Option<(String, String, i32, Option<String>, String)>, String> {
    let mut conn = tokio::time::timeout(Duration::from_secs(5), pool.get_conn())
        .await
        .map_err(|_| "timeout koneksi MySQL".to_string())?
        .map_err(|e| format!("koneksi MySQL gagal: {e}"))?;

    let row: Option<(String, String, i32, Option<String>, Option<String>)> = conn
        .exec_first(
            "SELECT nama, prodi, semester, password_hash, role FROM mahasiswa WHERE nim = :nim LIMIT 1",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query mahasiswa gagal: {e}"))?;

    drop(conn);
    Ok(row.map(|(nama, prodi, sem, pw, role)| {
        let normalized_role = role
            .unwrap_or_else(|| "mahasiswa".to_string())
            .trim()
            .to_lowercase();
        (nama, prodi, sem, pw, normalized_role)
    }))
}

async fn handle_auth_step(
    db_pool: Option<&Pool>,
    auth_sessions: &RwLock<HashMap<String, AuthState>>,
    user_id: &str,
    message: &str,
    dev_skip_auth: bool,
) -> Result<(String, String), String> {
    if dev_skip_auth {
        let nim = extract_nim_candidate(message).unwrap_or_else(|| "202301001".to_string());
        return Ok((nim, "admin".to_string()));
    }

    let trimmed = message.trim();
    let lower = trimmed.to_lowercase();

    if lower == "logout" || lower == "ganti akun" || lower == "keluar" {
        let mut guard = auth_sessions.write().await;
        guard.insert(user_id.to_string(), AuthState::AwaitNim);
        return Err(
            "Sesi direset. Silakan masukkan **NIM** kamu untuk identifikasi ulang.".to_string(),
        );
    }

    let current_state = {
        let guard = auth_sessions.read().await;
        guard.get(user_id).cloned().unwrap_or(AuthState::AwaitNim)
    };

    match current_state {
        AuthState::Authenticated { nim, role } => {
            if let Some(new_nim) = extract_nim_candidate(trimmed) {
                if new_nim != nim {
                    if let Some(pool) = db_pool {
                        if let Some((nama, _, _, _, _)) = find_mahasiswa_by_nim(pool, &new_nim).await?
                        {
                            let mut guard = auth_sessions.write().await;
                            guard.insert(
                                user_id.to_string(),
                                AuthState::AwaitPassword {
                                    nim: new_nim.clone(),
                                },
                            );
                            return Err(format!(
                                "Akun ditemukan: **{nama}** (NIM {new_nim}). Silakan masukkan **password** kamu untuk melanjutkan."
                            ));
                        }
                    }
                    return Err(format!(
                        "NIM `{new_nim}` tidak ditemukan di database mahasiswa."
                    ));
                }
            }
            Ok((nim, role))
        }
        AuthState::AwaitNim => {
            let nim = extract_nim_candidate(trimmed).ok_or_else(|| {
                "Halo! Sebelum melanjutkan, silakan masukkan **NIM** kamu terlebih dahulu (contoh: `202301001`)."
                    .to_string()
            })?;

            let Some(pool) = db_pool else {
                return Err(
                    "Database MySQL belum terhubung (`DATABASE_URL` kosong), verifikasi user belum dapat dilakukan."
                        .to_string(),
                );
            };

            match find_mahasiswa_by_nim(pool, &nim).await? {
                Some((nama, prodi, sem, _, _)) => {
                    let mut guard = auth_sessions.write().await;
                    guard.insert(
                        user_id.to_string(),
                        AuthState::AwaitPassword { nim: nim.clone() },
                    );
                    Err(format!(
                        "Halo **{nama}** ({prodi}, semester {sem}). Silakan masukkan **password** akun kamu untuk verifikasi."
                    ))
                }
                None => Err(format!(
                    "NIM `{nim}` tidak terdaftar. Silakan masukkan **NIM** yang valid."
                )),
            }
        }
        AuthState::AwaitPassword { nim } => {
            let Some(pool) = db_pool else {
                return Err(
                    "Database MySQL belum terhubung, verifikasi password gagal.".to_string(),
                );
            };

            let Some((nama, _, _, stored_hash, role)) = find_mahasiswa_by_nim(pool, &nim).await?
            else {
                let mut guard = auth_sessions.write().await;
                guard.insert(user_id.to_string(), AuthState::AwaitNim);
                return Err(
                    "Data NIM tidak ditemukan. Silakan masukkan **NIM** kamu kembali.".to_string(),
                );
            };

            let expected_hash = stored_hash.unwrap_or_else(|| sha256_hex("123456"));
            let input_hash = sha256_hex(trimmed);

            if input_hash == expected_hash {
                let mut guard = auth_sessions.write().await;
                guard.insert(
                    user_id.to_string(),
                    AuthState::Authenticated {
                        nim: nim.clone(),
                        role: role.clone(),
                    },
                );
                let role_label = if role == "admin" {
                    " [Role: ADMIN]"
                } else {
                    ""
                };
                Err(format!(
                    "Verifikasi berhasil! Selamat datang, **{nama}** (NIM {nim}){role_label}. Sekarang kamu bisa menanyakan tagihan UKT, jadwal/KRS/nilai, atau tanya AI."
                ))
            } else {
                Err(
                    "Password salah. Silakan coba masukkan **password** kamu lagi (atau ketik `ganti akun` untuk ganti NIM)."
                        .to_string(),
                )
            }
        }
    }
}

fn classify_intent(message: &str) -> HybridIntent {
    let lower = message.trim().to_lowercase();

    if lower.starts_with("admin ")
        || lower.starts_with("/admin")
        || lower.starts_with("ubah kode")
        || lower.starts_with("tulis kode")
    {
        return HybridIntent::AdminCode;
    }

    if lower.contains("ukt")
        || lower.contains("tagihan")
        || lower.contains("bayar")
        || lower.contains("spp")
        || lower.contains("lunas")
    {
        return HybridIntent::Keuangan;
    }

    if lower.contains("krs")
        || lower.contains("nilai")
        || lower.contains("jadwal")
        || lower.contains("akademik")
        || lower.contains("sks")
        || lower.contains("kuliah")
    {
        return HybridIntent::Akademik;
    }

    HybridIntent::GeneralAi
}

fn sanitize_project_rel_path(rel_path: &str) -> Result<PathBuf, String> {
    let cleaned = rel_path.trim().trim_start_matches('/').trim_start_matches('\\');
    let path = Path::new(cleaned);
    if path.as_os_str().is_empty() {
        return Err("Path file kosong.".to_string());
    }

    for comp in path.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return Err("Path file tidak valid atau melampaui direktori proyek.".to_string()),
        }
    }

    let allowed = cleaned.starts_with("src/")
        || cleaned.starts_with("src\\")
        || cleaned.eq_ignore_ascii_case("Cargo.toml");

    if !allowed {
        return Err(
            "Keamanan mode dev: hanya file di dalam `src/` atau `Cargo.toml` yang boleh diubah lewat prompt admin."
                .to_string(),
        );
    }

    Ok(PathBuf::from(cleaned))
}

fn backup_file_path(rel_path: &Path) -> PathBuf {
    let safe_name = rel_path
        .to_string_lossy()
        .replace(['/', '\\', ':'], "_");
    PathBuf::from(".admin_backups").join(format!("{safe_name}.bak"))
}

fn strip_code_fences(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("```") {
        let mut lines = trimmed.lines();
        let _first = lines.next();
        let mut collected: Vec<&str> = lines.collect();
        if let Some(last) = collected.last() {
            if last.trim().starts_with("```") {
                collected.pop();
            }
        }
        collected.join("\n")
    } else {
        trimmed.to_string()
    }
}

async fn run_cargo_check() -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(45),
        tokio::process::Command::new("cargo")
            .arg("check")
            .output(),
    )
    .await
    .map_err(|_| "`cargo check` melewati batas waktu 45 detik".to_string())?
    .map_err(|e| format!("gagal menjalankan `cargo check`: {e}"))?;

    if output.status.success() {
        Ok("`cargo check` sukses (0 error).".to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tail: String = stderr
            .lines()
            .rev()
            .take(15)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join("\n");
        Err(format!("`cargo check` gagal:\n{tail}"))
    }
}

async fn handle_admin_code_prompt(
    http_client: &reqwest::Client,
    router_9router_url: &str,
    api_key: Option<&str>,
    model: &str,
    role: &str,
    enable_admin_code_prompt: bool,
    message: &str,
) -> String {
    if role != "admin" {
        return "Akses ditolak: perintah kode admin hanya tersedia untuk akun dengan role `admin`."
            .to_string();
    }

    if !enable_admin_code_prompt {
        return "Fitur edit kode via prompt belum aktif. Set `ENABLE_ADMIN_CODE_PROMPT=true` pada environment sebelum menjalankan server."
            .to_string();
    }

    let trimmed = message.trim();
    let lower = trimmed.to_lowercase();

    if let Some(rest) = lower.strip_prefix("admin undo ") {
        let raw_path = &trimmed[trimmed.len() - rest.len()..];
        let rel_path = match sanitize_project_rel_path(raw_path) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let bak_path = backup_file_path(&rel_path);
        match tokio::fs::read_to_string(&bak_path).await {
            Ok(old_content) => {
                if let Err(e) = tokio::fs::write(&rel_path, old_content).await {
                    return format!("Gagal me-restore `{}`: {e}", rel_path.display());
                }
                match run_cargo_check().await {
                    Ok(chk) => format!(
                        "File `{}` berhasil di-restore dari backup. {chk}",
                        rel_path.display()
                    ),
                    Err(chk_err) => format!(
                        "File `{}` di-restore, namun {chk_err}",
                        rel_path.display()
                    ),
                }
            }
            Err(_) => format!(
                "Tidak ditemukan backup untuk `{}` di `{}`.",
                rel_path.display(),
                bak_path.display()
            ),
        }
    } else if let Some(rest) = lower.strip_prefix("admin baca file ") {
        let raw_path = &trimmed[trimmed.len() - rest.len()..];
        let rel_path = match sanitize_project_rel_path(raw_path) {
            Ok(p) => p,
            Err(e) => return e,
        };
        match tokio::fs::read_to_string(&rel_path).await {
            Ok(content) => {
                let preview: String = content.chars().take(1200).collect();
                format!(
                    "Cuplikan `{}` ({} byte):\n```rust\n{}\n```",
                    rel_path.display(),
                    content.len(),
                    preview
                )
            }
            Err(e) => format!("Gagal membaca `{}`: {e}", rel_path.display()),
        }
    } else {
        let body_after_prefix = if trimmed.len() >= 6 && trimmed[..6].eq_ignore_ascii_case("admin ") {
            trimmed[6..].trim()
        } else {
            trimmed
        };

        let body_clean = body_after_prefix
            .strip_prefix("ubah ")
            .or_else(|| body_after_prefix.strip_prefix("tulis file "))
            .or_else(|| body_after_prefix.strip_prefix("tulis "))
            .unwrap_or(body_after_prefix)
            .trim();

        let Some((path_part, instruction_part)) = body_clean.split_once(':') else {
            return "Format perintah admin:\n• `admin ubah src/main.rs: <instruksi perubahan>`\n• `admin tulis file src/main.rs: <instruksi isi file>`\n• `admin baca file src/main.rs`\n• `admin undo src/main.rs`"
                .to_string();
        };

        let rel_path = match sanitize_project_rel_path(path_part) {
            Ok(p) => p,
            Err(e) => return e,
        };
        let instruction = instruction_part.trim();
        if instruction.is_empty() {
            return "Instruksi perubahan kode tidak boleh kosong.".to_string();
        }

        let existing_content = tokio::fs::read_to_string(&rel_path)
            .await
            .unwrap_or_default();

        let sys_prompt = "Kamu adalah asisten coding Rust untuk proyek gateway-unsurya. Kembalikan HANYA isi lengkap file baru tanpa penjelasan tambahan dan tanpa blok markdown ```.";
        let user_prompt = format!(
            "File target: {}\nInstruksi admin: {}\n\nIsi file saat ini:\n{}",
            rel_path.display(),
            instruction,
            existing_content
        );

        let ai_code_raw = match tokio::time::timeout(
            Duration::from_secs(25),
            call_9router_with_prompt(
                http_client,
                router_9router_url,
                api_key,
                model,
                sys_prompt,
                &user_prompt,
                Some(2048),
            ),
        )
        .await
        {
            Ok(Ok(txt)) => txt,
            Ok(Err(e)) => return format!("Gagal menghasilkan kode dari AI: {e}"),
            Err(_) => return "Pembuatan kode dari AI timeout setelah 25 detik.".to_string(),
        };

        let new_code = strip_code_fences(&ai_code_raw);
        if new_code.trim().is_empty() {
            return "AI mengembalikan kode kosong, perubahan dibatalkan.".to_string();
        }

        let bak_path = backup_file_path(&rel_path);
        if let Some(parent) = bak_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        if !existing_content.is_empty() {
            let _ = tokio::fs::write(&bak_path, &existing_content).await;
        }

        if let Some(parent) = rel_path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
        }

        if let Err(e) = tokio::fs::write(&rel_path, &new_code).await {
            return format!("Gagal menulis ke `{}`: {e}", rel_path.display());
        }

        match run_cargo_check().await {
            Ok(chk) => format!(
                "Berhasil memperbarui `{}` (backup: `{}`). {chk}\nJalankan ulang `cargo run` untuk menerapkan perubahan yang berjalan.",
                rel_path.display(),
                bak_path.display()
            ),
            Err(chk_err) => format!(
                "File `{}` sudah ditulis (backup: `{}`), namun {chk_err}\nGunakan `admin undo {}` jika ingin membatalkan.",
                rel_path.display(),
                bak_path.display(),
                rel_path.display()
            ),
        }
    }
}

fn format_rupiah(amount: i64) -> String {
    let s = amount.abs().to_string();
    let mut out = String::new();
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if amount < 0 {
        format!("-Rp{formatted}")
    } else {
        format!("Rp{formatted}")
    }
}

async fn query_keuangan_mysql(pool: &Pool, nim: &str) -> Result<String, String> {
    let mut conn = tokio::time::timeout(Duration::from_secs(5), pool.get_conn())
        .await
        .map_err(|_| "timeout koneksi MySQL".to_string())?
        .map_err(|e| format!("koneksi MySQL gagal: {e}"))?;

    let mhs: Option<(String, String, i32)> = conn
        .exec_first(
            "SELECT nama, prodi, semester FROM mahasiswa WHERE nim = :nim LIMIT 1",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query mahasiswa gagal: {e}"))?;

    let rows: Vec<(String, i64, String, String)> = conn
        .exec(
            "SELECT periode, nominal, status_bayar, DATE_FORMAT(jatuh_tempo, '%Y-%m-%d') FROM tagihan_ukt WHERE nim = :nim ORDER BY id DESC",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query tagihan_ukt gagal: {e}"))?;

    drop(conn);

    if rows.is_empty() {
        return Ok(format!("Belum ada catatan tagihan UKT untuk NIM {nim}."));
    }

    let mut total_all: i64 = 0;
    let mut belum_lunas_total: i64 = 0;
    let mut ada_belum_lunas = false;

    for (_, nominal, status_bayar, _) in &rows {
        total_all += *nominal;
        if !status_bayar.to_uppercase().contains("LUNAS")
            || status_bayar.to_uppercase().contains("BELUM")
        {
            ada_belum_lunas = true;
            belum_lunas_total += *nominal;
        }
    }

    let status_ringkasan = if !ada_belum_lunas {
        "Sudah lunas semua."
    } else {
        "Belum lunas."
    };

    let nama_label = match mhs {
        Some((nama, prodi, sem)) => format!("{nama} (NIM {nim}, {prodi} sem. {sem})"),
        None => format!("NIM {nim}"),
    };

    let mut reply = format!(
        "Tagihan UKT {nama_label} — {status_ringkasan}\nTotal keseluruhan: {}",
        format_rupiah(total_all)
    );

    if ada_belum_lunas {
        reply.push_str(&format!(
            "\nSisa yang belum lunas: {}",
            format_rupiah(belum_lunas_total)
        ));
    }

    for (periode, nominal, status_bayar, jatuh_tempo) in rows {
        reply.push_str(&format!(
            "\n• {periode}: {} ({status_bayar}, jatuh tempo {jatuh_tempo})",
            format_rupiah(nominal)
        ));
    }

    Ok(reply)
}

async fn query_akademik_mysql(pool: &Pool, nim: &str, message: &str) -> Result<String, String> {
    let lower = message.to_lowercase();
    let filter_jenis = if lower.contains("krs") {
        Some("KRS")
    } else if lower.contains("nilai") {
        Some("NILAI")
    } else if lower.contains("jadwal") || lower.contains("kuliah") {
        Some("JADWAL")
    } else {
        None
    };

    let mut conn = tokio::time::timeout(Duration::from_secs(5), pool.get_conn())
        .await
        .map_err(|_| "timeout koneksi MySQL".to_string())?
        .map_err(|e| format!("koneksi MySQL gagal: {e}"))?;

    let mhs: Option<(String, String, i32)> = conn
        .exec_first(
            "SELECT nama, prodi, semester FROM mahasiswa WHERE nim = :nim LIMIT 1",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query mahasiswa gagal: {e}"))?;

    let rows: Vec<(String, String, String, String)> = if let Some(jenis) = filter_jenis {
        conn.exec(
            "SELECT jenis, kode_mk, mata_kuliah, info_detail FROM jadwal_akademik WHERE nim = :nim AND jenis = :jenis ORDER BY id ASC",
            params! { "nim" => nim, "jenis" => jenis },
        )
        .await
        .map_err(|e| format!("query jadwal_akademik gagal: {e}"))?
    } else {
        conn.exec(
            "SELECT jenis, kode_mk, mata_kuliah, info_detail FROM jadwal_akademik WHERE nim = :nim ORDER BY id ASC",
            params! { "nim" => nim },
        )
        .await
        .map_err(|e| format!("query jadwal_akademik gagal: {e}"))?
    };

    drop(conn);

    if rows.is_empty() {
        return Ok(format!("Belum ada data akademik untuk NIM {nim}."));
    }

    let nama_label = match mhs {
        Some((nama, prodi, sem)) => format!("{nama} (NIM {nim}, {prodi} sem. {sem})"),
        None => format!("NIM {nim}"),
    };

    let mut reply = format!("Info akademik {nama_label}:");
    for (jenis, kode_mk, mata_kuliah, info_detail) in rows {
        reply.push_str(&format!(
            "\n• [{jenis}] {kode_mk} {mata_kuliah} — {info_detail}"
        ));
    }

    Ok(reply)
}

async fn process_chat_request(state: &AppState, payload: IncomingRequest) -> GatewayResponse {
    let cache_key = build_cache_key(&payload.channel, &payload.message);

    if let Some(client) = &state.redis_client {
        if let Ok(Ok(mut conn)) = tokio::time::timeout(
            Duration::from_millis(300),
            client.get_multiplexed_async_connection(),
        )
        .await
        {
            let cached: Option<String> = redis::cmd("GET")
                .arg(&cache_key)
                .query_async(&mut conn)
                .await
                .unwrap_or(None);

            if let Some(cached_reply) = cached {
                return GatewayResponse {
                    status: "ok",
                    source: "redis_cache_hit",
                    user_id: payload.user_id,
                    reply: cached_reply,
                };
            }

            let chat_id_str = payload
                .chat_id
                .map(|id| id.to_string())
                .unwrap_or_default();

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
                .arg("chat_id")
                .arg(&chat_id_str)
                .arg("message")
                .arg(&payload.message)
                .query_async(&mut conn)
                .await;

            return GatewayResponse {
                status: "queued",
                source: "cache_miss_to_redis_stream",
                user_id: payload.user_id,
                reply: format!("Permintaan '{}' sedang diproses", payload.message),
            };
        }
    }

    let reply = route_and_process(
        state.db_pool.as_ref(),
        &state.http_client,
        &state.router_9router_url,
        state.router_9router_api_key.as_deref(),
        &state.router_9router_model,
        &payload.user_id,
        &payload.message,
        &state.auth_sessions,
        state.dev_skip_auth,
        state.enable_admin_code_prompt,
    )
    .await;

    GatewayResponse {
        status: "ok",
        source: "direct_without_redis",
        user_id: payload.user_id,
        reply,
    }
}

async fn handle_chat(
    State(state): State<Arc<AppState>>,
    Json(payload): Json<IncomingRequest>,
) -> Result<Json<GatewayResponse>, StatusCode> {
    let resp = process_chat_request(&state, payload).await;
    Ok(Json(resp))
}

async fn run_telegram_poller(state: Arc<AppState>, bot_token: String) {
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

async fn run_stream_worker(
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

async fn route_and_process(
    db_pool: Option<&Pool>,
    http_client: &reqwest::Client,
    router_9router_url: &str,
    api_key: Option<&str>,
    model: &str,
    user_id: &str,
    message: &str,
    auth_sessions: &RwLock<HashMap<String, AuthState>>,
    dev_skip_auth: bool,
    enable_admin_code_prompt: bool,
) -> String {
    let (_nim, role) =
        match handle_auth_step(db_pool, auth_sessions, user_id, message, dev_skip_auth).await {
            Ok(session_info) => session_info,
            Err(prompt_or_msg) => return prompt_or_msg,
        };

    match classify_intent(message) {
        HybridIntent::AdminCode => {
            handle_admin_code_prompt(
                http_client,
                router_9router_url,
                api_key,
                model,
                &role,
                enable_admin_code_prompt,
                message,
            )
            .await
        }
        HybridIntent::Keuangan => {
            if let Some(pool) = db_pool {
                match query_keuangan_mysql(pool, &_nim).await {
                    Ok(db_reply) => return db_reply,
                    Err(err) => {
                        warn!("Fallback Keuangan karena error MySQL: {err}");
                        return format!(
                            "Belum bisa membaca data UKT dari MySQL ({err}). Coba pastikan layanan MySQL aktif dan DATABASE_URL benar."
                        );
                    }
                }
            }
            "DATABASE_URL belum diset, sehingga data tagihan UKT belum terhubung ke MySQL."
                .to_string()
        }
        HybridIntent::Akademik => {
            if let Some(pool) = db_pool {
                match query_akademik_mysql(pool, &_nim, message).await {
                    Ok(db_reply) => return db_reply,
                    Err(err) => {
                        warn!("Fallback Akademik karena error MySQL: {err}");
                        return format!(
                            "Belum bisa membaca data akademik dari MySQL ({err}). Coba pastikan layanan MySQL aktif dan DATABASE_URL benar."
                        );
                    }
                }
            }
            "DATABASE_URL belum diset, sehingga data akademik belum terhubung ke MySQL."
                .to_string()
        }
        HybridIntent::GeneralAi => {
            match tokio::time::timeout(
                Duration::from_secs(15),
                call_9router_with_prompt(
                    http_client,
                    router_9router_url,
                    api_key,
                    model,
                    "Asisten kampus singkat dalam bahasa Indonesia.",
                    message,
                    Some(150),
                ),
            )
            .await
            {
                Ok(Ok(ai_reply)) => format!("[Hermes AI] {ai_reply}"),
                Ok(Err(err)) => {
                    error!("Gagal memanggil AI upstream: {err}");
                    format!(
                        "[Hermes AI Fallback] Permintaan '{}' diterima, namun layanan AI belum dapat merespons ({err}).",
                        message.trim()
                    )
                }
                Err(_) => {
                    warn!("Pemanggilan AI timeout setelah 15 detik");
                    format!(
                        "[Hermes AI Fallback] Permintaan '{}' diterima, namun respons AI melewati batas waktu 15 detik.",
                        message.trim()
                    )
                }
            }
        }
    }
}

async fn call_9router_with_prompt(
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

fn parse_stream_entries(val: redis::Value) -> Vec<(String, HashMap<String, String>)> {
    let mut result = Vec::new();
    let redis::Value::Array(streams) = val else {
        return result;
    };

    for stream in streams {
        let redis::Value::Array(stream_parts) = stream else {
            continue;
        };
        if stream_parts.len() < 2 {
            continue;
        }
        let redis::Value::Array(entries) = &stream_parts[1] else {
            continue;
        };
        for entry in entries {
            let redis::Value::Array(entry_parts) = entry else {
                continue;
            };
            if entry_parts.len() < 2 {
                continue;
            }
            let Some(id) = value_to_string(&entry_parts[0]) else {
                continue;
            };
            let mut map = HashMap::new();
            if let redis::Value::Array(kv_list) = &entry_parts[1] {
                let mut i = 0;
                while i + 1 < kv_list.len() {
                    if let (Some(k), Some(v)) =
                        (value_to_string(&kv_list[i]), value_to_string(&kv_list[i + 1]))
                    {
                        map.insert(k, v);
                    }
                    i += 2;
                }
            }
            result.push((id, map));
        }
    }

    result
}

fn value_to_string(v: &redis::Value) -> Option<String> {
    match v {
        redis::Value::BulkString(bytes) => String::from_utf8(bytes.clone()).ok(),
        redis::Value::SimpleString(s) => Some(s.clone()),
        _ => None,
    }
}



