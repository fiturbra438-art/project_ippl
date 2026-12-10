#![allow(clippy::result_large_err)]

use axum::{
    async_trait,
    extract::{ConnectInfo, FromRequestParts, State},
    http::{request::Parts, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use bcrypt::{hash, verify};
use chrono::{Duration, Utc};
use jsonwebtoken::{encode, EncodingKey, Header};
use std::net::SocketAddr;
use std::sync::Arc;

use crate::models::{Claims, PaketLangganan};
use crate::schemas::{
    ApiResponse, KaryawanAuthResponse, LoginKaryawanRequest, LoginOwnerRequest, OwnerAuthResponse,
    RegisterOwnerRequest, ResendOtpRequest, UpgradeTierRequest, Verify2FARequest,
};
use crate::state::AppState;

pub struct ClientIp(pub String);

#[async_trait]
impl FromRequestParts<Arc<AppState>> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let peer_addr = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ci| ci.0);
        let ip = crate::ratelimit::extract_client_ip_with_hops(
            &parts.headers,
            peer_addr,
            state.auth_config.trust_proxy_headers,
            state.auth_config.trust_cloudflare_headers,
            state.auth_config.trusted_proxy_hops,
        );
        Ok(ClientIp(ip))
    }
}

pub(crate) async fn hash_password_async(password: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || hash(&password, 12))
        .await
        .map_err(|e| format!("Task bcrypt gagal: {}", e))?
        .map_err(|e| e.to_string())
}

pub(crate) async fn verify_password_async(password: String, password_hash: String) -> bool {
    tokio::task::spawn_blocking(move || verify(&password, &password_hash).unwrap_or(false))
        .await
        .unwrap_or(false)
}

// Helper membuat JWT Token
pub fn generate_token(
    sub: &str,
    user_id: i64,
    role: &str,
    owner_id: i64,
    tier: Option<String>,
    secret: &str,
) -> Result<String, String> {
    let expiration = Utc::now()
        .checked_add_signed(Duration::days(7))
        .expect("valid timestamp")
        .timestamp() as usize;

    let claims = Claims {
        sub: sub.to_string(),
        user_id,
        role: role.to_string(),
        owner_id,
        tier,
        exp: expiration,
    };

    encode(
        &Header::default(),
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .map_err(|e| e.to_string())
}

// Helper validasi JWT Token dari Header
pub fn extract_claims_from_token(token: &str, secret: &str) -> Result<Claims, String> {
    use jsonwebtoken::{decode, DecodingKey, Validation};
    let token_data = decode::<Claims>(
        token,
        &DecodingKey::from_secret(secret.as_bytes()),
        &Validation::default(),
    )
    .map_err(|e| e.to_string())?;
    Ok(token_data.claims)
}

pub fn extract_claims(headers: &axum::http::HeaderMap, secret: &str) -> Option<Claims> {
    if let Some(auth_header) = headers.get("Authorization").and_then(|h| h.to_str().ok()) {
        if let Some(token) = auth_header.strip_prefix("Bearer ") {
            return extract_claims_from_token(token, secret).ok();
        }
    }
    None
}

// Perbandingan waktu-konstan untuk mencegah timing attack pada kode OTP.
fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

// Strict Auth Extractor: Menolak semua request tanpa token JWT yang sah
pub fn require_claims(
    headers: &axum::http::HeaderMap,
    secret: &str,
) -> Result<Claims, (StatusCode, Json<ApiResponse<serde_json::Value>>)> {
    match extract_claims(headers, secret) {
        Some(claims) => Ok(claims),
        None => Err((
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse {
                status: "error".to_string(),
                message:
                    "Akses ditolak: Autentikasi diperlukan. Silakan sertakan token JWT yang valid."
                        .to_string(),
                data: None,
            }),
        )),
    }
}

pub fn access_error(status: StatusCode) -> Response {
    (
        status,
        Json(ApiResponse::<()> {
            status: "error".to_string(),
            message: "Akses ditolak atau validasi akses gagal.".to_string(),
            data: None,
        }),
    )
        .into_response()
}

fn too_many_requests<T>() -> (StatusCode, Json<ApiResponse<T>>) {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(ApiResponse {
            status: "error".to_string(),
            message: "Terlalu banyak percobaan. Silakan coba lagi nanti.".to_string(),
            data: None,
        }),
    )
}

fn limit_auth(state: &AppState, action: &str, ip: &str, account: &str) -> bool {
    state
        .rate_limiter
        .allow_ip_and_account(action, ip, account, &state.auth_config)
}

async fn audit_auth_failure(
    state: &AppState,
    owner_id: i32,
    email: &str,
    role: &str,
    aksi: &str,
    detail: &str,
) {
    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, $4, 'auth', $5, $6, now())",
    )
    .bind(owner_id)
    .bind(email)
    .bind(role)
    .bind(aksi)
    .bind(email)
    .bind(detail)
    .execute(&state.db)
    .await;
}

#[allow(clippy::result_large_err)]
pub async fn validate_claims(state: &AppState, mut claims: Claims) -> Result<Claims, Response> {
    let account = sqlx::query_as::<_, (String, String, i64, Option<String>)>(
        "SELECT u.email, u.role, o.id::bigint, o.tier FROM users u
         JOIN users o ON o.id = CASE WHEN u.role = 'owner' THEN u.id ELSE u.owner_id END
         WHERE u.id::bigint = $1 AND u.aktif = true AND o.aktif = true AND o.role = 'owner'",
    )
    .bind(claims.user_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| {
        state.metrics.inc_db_error();
        access_error(StatusCode::SERVICE_UNAVAILABLE)
    })?;
    let Some((email, role, owner_id, tier)) = account else {
        return Err(access_error(StatusCode::UNAUTHORIZED));
    };
    if owner_id != claims.owner_id {
        return Err(access_error(StatusCode::UNAUTHORIZED));
    }
    let normalized_role = if role == "admin_gudang" {
        "kepala_gudang".to_string()
    } else {
        role
    };
    if normalized_role == "auditor" {
        return Err(access_error(StatusCode::FORBIDDEN));
    }
    claims.sub = email;
    claims.role = normalized_role;
    claims.tier = tier;
    Ok(claims)
}

#[allow(clippy::result_large_err)]
pub async fn ensure_unit_access_with_executor<'e, E>(
    executor: E,
    metrics: &crate::observability::AppMetrics,
    claims: &Claims,
    unit_id: i64,
) -> Result<(), Response>
where
    E: sqlx::PgExecutor<'e>,
{
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM business_units u WHERE u.id::bigint = $1 AND u.owner_id::bigint = $2
         AND ($3 OR EXISTS(SELECT 1 FROM user_units uu WHERE uu.unit_id = u.id AND uu.user_id::bigint = $4)))"
    )
    .bind(unit_id)
    .bind(claims.owner_id)
    .bind(claims.role == "owner")
    .bind(claims.user_id)
    .fetch_one(executor)
    .await
    .map_err(|_| {
        metrics.inc_db_error();
        access_error(StatusCode::SERVICE_UNAVAILABLE)
    })?;
    if allowed {
        Ok(())
    } else {
        Err(access_error(StatusCode::FORBIDDEN))
    }
}

#[allow(clippy::result_large_err)]
pub async fn ensure_unit_access(
    state: &AppState,
    claims: &Claims,
    unit_id: i64,
) -> Result<(), Response> {
    ensure_unit_access_with_executor(&state.db, &state.metrics, claims, unit_id).await
}

#[allow(clippy::result_large_err)]
pub async fn accessible_unit_ids(state: &AppState, claims: &Claims) -> Result<Vec<i32>, Response> {
    sqlx::query_scalar(
        "SELECT u.id FROM business_units u WHERE u.owner_id::bigint = $1
         AND ($2 OR EXISTS(SELECT 1 FROM user_units uu WHERE uu.unit_id = u.id AND uu.user_id::bigint = $3))"
    ).bind(claims.owner_id).bind(claims.role == "owner").bind(claims.user_id)
        .fetch_all(&state.db).await.map_err(|_| {
            state.metrics.inc_db_error();
            access_error(StatusCode::SERVICE_UNAVAILABLE)
        })
}

#[async_trait]
impl FromRequestParts<Arc<AppState>> for Claims {
    type Rejection = Response;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<AppState>,
    ) -> Result<Self, Self::Rejection> {
        let claims =
            require_claims(&parts.headers, &state.jwt_secret).map_err(|err| err.into_response())?;
        validate_claims(state, claims).await
    }
}

// PROFIL SESI SAAT INI (Claims sudah memvalidasi akun aktif ke DB)
pub async fn me(State(state): State<Arc<AppState>>, claims: Claims) -> impl IntoResponse {
    let row = sqlx::query_as::<_, (String, String, Option<String>, Option<i32>)>(
        "SELECT nama, email, tier, sisa_kuota_ai FROM users WHERE id::bigint = $1",
    )
    .bind(claims.user_id)
    .fetch_optional(&state.db)
    .await;
    let Ok(Some((nama, email, tier, sisa_kuota_ai))) = row else {
        return access_error(StatusCode::UNAUTHORIZED);
    };
    let unit_akses_ids: Vec<i64> = if claims.role == "owner" {
        Vec::new()
    } else {
        sqlx::query_scalar("SELECT unit_id::bigint FROM user_units WHERE user_id::bigint = $1")
            .bind(claims.user_id)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default()
    };
    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Sesi valid.".to_string(),
            data: Some(serde_json::json!({
                "id": claims.user_id,
                "nama": nama,
                "email": email,
                "peran": claims.role,
                "owner_id": claims.owner_id,
                "tier": tier,
                "sisa_kuota_ai": sisa_kuota_ai,
                "unit_akses_ids": unit_akses_ids,
            })),
        }),
    )
        .into_response()
}

/// Otorisasi terpusat untuk endpoint administratif.
#[allow(clippy::result_large_err)]
pub fn ensure_roles(claims: &Claims, allowed: &[&str]) -> Result<(), Response> {
    if allowed.iter().any(|role| *role == claims.role) {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Anda tidak memiliki hak untuk melakukan tindakan ini.".to_string(),
                data: None,
            }),
        )
            .into_response())
    }
}

/// Otorisasi terpusat berbasis header (kompatibilitas).
#[allow(dead_code)]
#[allow(clippy::result_large_err)]
pub fn require_roles(
    headers: &axum::http::HeaderMap,
    secret: &str,
    allowed: &[&str],
) -> Result<Claims, axum::response::Response> {
    let claims = require_claims(headers, secret).map_err(|err| err.into_response())?;
    ensure_roles(&claims, allowed)?;
    Ok(claims)
}

// 1. REGISTER OWNER (Hanya Owner yang bisa register mandiri; terlindungi rate-limit, cooldown OTP, & anti-enumerasi)
pub async fn register_owner(
    State(state): State<Arc<AppState>>,
    ClientIp(client_ip): ClientIp,
    Json(payload): Json<RegisterOwnerRequest>,
) -> impl IntoResponse {
    let account_key = payload.email.trim().to_lowercase();
    if payload.nama.trim().is_empty()
        || payload.nama_bisnis_induk.trim().is_empty()
        || !account_key.contains('@')
        || account_key.len() < 5
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Data registrasi belum lengkap atau format email tidak valid.".to_string(),
                data: None,
            }),
        );
    }

    if payload.password.len() < 10 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Kata sandi minimal 10 karakter.".to_string(),
                data: None,
            }),
        );
    }

    if !limit_auth(&state, "owner-register", &client_ip, &account_key) {
        return too_many_requests::<serde_json::Value>();
    }

    if !state.rate_limiter.cooldown(
        &format!("owner-otp:akun:{account_key}"),
        state.auth_config.otp_cooldown,
    ) {
        return too_many_requests::<serde_json::Value>();
    }

    let otp_code = crate::email::generate_dynamic_otp();
    let expires_at = Utc::now() + Duration::minutes(5);

    let existing_row: Result<
        Option<(i32, String, bool, String, Option<chrono::NaiveDateTime>)>,
        sqlx::Error,
    > = sqlx::query_as(
        "SELECT id, role, aktif, password_hash, otp_expires_at
         FROM users
         WHERE LOWER(email) = LOWER($1)",
    )
    .bind(&account_key)
    .fetch_optional(&state.db)
    .await;

    let mut should_send_otp = false;
    match existing_row {
        Ok(None) => {
            let password_hash = match hash_password_async(payload.password.clone()).await {
                Ok(h) => h,
                Err(_) => {
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ApiResponse::<serde_json::Value> {
                            status: "error".to_string(),
                            message: "Gagal mengenkripsi kata sandi.".to_string(),
                            data: None,
                        }),
                    );
                }
            };
            let inserted: Result<(i32,), sqlx::Error> = sqlx::query_as(
                "INSERT INTO users (nama, email, password_hash, role, aktif, nama_perusahaan, tier, kuota_unit_usaha, sisa_kuota_ai, is_2fa_active, otp_code, otp_expires_at)
                 VALUES ($1, LOWER($2), $3, 'owner', false, $4, 'free', 2, 20, true, $5, $6)
                 RETURNING id",
            )
            .bind(payload.nama.trim())
            .bind(&account_key)
            .bind(&password_hash)
            .bind(payload.nama_bisnis_induk.trim())
            .bind(&otp_code)
            .bind(expires_at.naive_utc())
            .fetch_one(&state.db)
            .await;
            if inserted.is_ok() {
                should_send_otp = true;
            }
        }
        Ok(Some((existing_id, role, aktif, existing_hash, existing_exp)))
            if role == "owner" && !aktif =>
        {
            // Hanya izinkan pembaruan akun pending jika password cocok dengan pendaftar asli
            // ATAU OTP pendaftaran sebelumnya sudah kedaluwarsa (mencegah takeover akun pending).
            let password_matches =
                verify_password_async(payload.password.clone(), existing_hash.clone()).await;
            let otp_expired = existing_exp
                .map(|exp| Utc::now().naive_utc() > exp)
                .unwrap_or(true);
            if password_matches || otp_expired {
                let new_hash = if password_matches {
                    existing_hash
                } else {
                    match hash_password_async(payload.password.clone()).await {
                        Ok(h) => h,
                        Err(_) => {
                            return (
                                StatusCode::INTERNAL_SERVER_ERROR,
                                Json(ApiResponse::<serde_json::Value> {
                                    status: "error".to_string(),
                                    message: "Gagal mengenkripsi kata sandi.".to_string(),
                                    data: None,
                                }),
                            );
                        }
                    }
                };
                if sqlx::query(
                    "UPDATE users
                     SET nama = $1, password_hash = $2, nama_perusahaan = $3,
                         otp_code = $4, otp_expires_at = $5, otp_attempts = 0
                     WHERE id = $6 AND role = 'owner' AND aktif = false",
                )
                .bind(payload.nama.trim())
                .bind(&new_hash)
                .bind(payload.nama_bisnis_induk.trim())
                .bind(&otp_code)
                .bind(expires_at.naive_utc())
                .bind(existing_id)
                .execute(&state.db)
                .await
                .is_ok()
                {
                    should_send_otp = true;
                }
            }
        }
        Ok(Some(_)) => {
            // Anti-enumerasi: jangan ubah akun aktif dan jangan bocorkan bahwa email sudah terdaftar
        }
        Err(e) => {
            tracing::error!("Gagal memeriksa status registrasi akun: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<serde_json::Value> {
                    status: "error".to_string(),
                    message: "Gagal memproses registrasi. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            );
        }
    }

    if should_send_otp {
        let email_owner = account_key.clone();
        let nama_owner = payload.nama.trim().to_string();
        tokio::spawn(async move {
            if let Err(e) = crate::email::send_otp_email(&email_owner, &nama_owner, &otp_code).await
            {
                tracing::error!(
                    "❌ Gagal mengirimkan email OTP registrasi ke {}: {}",
                    email_owner,
                    e
                );
            }
        });
    }

    (
        StatusCode::CREATED,
        Json(ApiResponse {
            status: "require_2fa".to_string(),
            message:
                "Permintaan registrasi diterima. Jika email dapat didaftarkan, kode OTP verifikasi telah dikirimkan ke email Anda."
                    .to_string(),
            data: Some(serde_json::json!({
                "email": account_key,
                "is_2fa": true,
            })),
        }),
    )
}

// 2. LOGIN OWNER (Membaca kredensial nyata dari PostgreSQL `users`)
pub async fn login_owner(
    State(state): State<Arc<AppState>>,
    ClientIp(client_ip): ClientIp,
    Json(payload): Json<LoginOwnerRequest>,
) -> impl IntoResponse {
    let account_key = payload.email.trim().to_lowercase();
    if !limit_auth(&state, "owner-login", &client_ip, &account_key) {
        return too_many_requests::<serde_json::Value>();
    }

    let owner_row = sqlx::query_as::<
        _,
        (
            i32,
            String,
            String,
            String,
            Option<String>,
            Option<bool>,
            Option<i32>,
            Option<i32>,
            Option<String>,
            bool,
        ),
    >(
        "SELECT id, nama, email, password_hash, tier, is_2fa_active, kuota_unit_usaha, sisa_kuota_ai, nama_perusahaan, aktif
         FROM users
         WHERE LOWER(email) = LOWER($1) AND role = 'owner' AND (aktif = true OR otp_code IS NOT NULL)",
    )
    .bind(&payload.email)
    .fetch_optional(&state.db)
    .await;

    let owner = match owner_row {
        Ok(Some(o)) => o,
        _ => {
            let _ = verify_password_async(
                payload.password.clone(),
                "$2b$12$OSmJoG1ewQ0v//oLU/QkF.ZDZO88qkBvK9IoKtebEH4ia4GgHUN6y".to_string(),
            )
            .await;
            return (
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse::<serde_json::Value> {
                    status: "error".to_string(),
                    message: "Email atau kata sandi tidak cocok.".to_string(),
                    data: None,
                }),
            );
        }
    };

    if !verify_password_async(payload.password.clone(), owner.3.clone()).await {
        audit_auth_failure(
            &state,
            owner.0,
            &owner.2,
            "owner",
            "login_gagal",
            "kredensial tidak cocok",
        )
        .await;
        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Email atau kata sandi tidak cocok.".to_string(),
                data: None,
            }),
        );
    }

    let is_2fa = owner.5.unwrap_or(true) || !owner.9;
    if is_2fa {
        if !state.rate_limiter.cooldown(
            &format!("owner-otp:akun:{account_key}"),
            state.auth_config.otp_cooldown,
        ) {
            return too_many_requests::<serde_json::Value>();
        }

        // Buat 6 angka OTP acak dinamis
        let otp_code = crate::email::generate_dynamic_otp();
        let expires_at = Utc::now() + Duration::minutes(5);

        // Simpan OTP, reset penghitung percobaan, dan masa kedaluwarsa
        if let Err(e) = sqlx::query(
            "UPDATE users
             SET otp_code = $1, otp_expires_at = $2, otp_attempts = 0
             WHERE id = $3",
        )
        .bind(&otp_code)
        .bind(expires_at.naive_utc())
        .bind(owner.0)
        .execute(&state.db)
        .await
        {
            tracing::error!("Gagal menyimpan OTP untuk owner #{}: {}", owner.0, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<serde_json::Value> {
                    status: "error".to_string(),
                    message: "Gagal membuat kode OTP. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            );
        }

        // Kirimkan OTP ke email Owner secara asynchronous
        let email_owner = owner.2.clone();
        let nama_owner = owner.1.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::email::send_otp_email(&email_owner, &nama_owner, &otp_code).await
            {
                tracing::error!("❌ Gagal mengirimkan email OTP ke {}: {}", email_owner, e);
            }
        });

        return (
            StatusCode::OK,
            Json(ApiResponse {
                status: "require_2fa".to_string(),
                message: "Verifikasi 2FA diperlukan. Kode OTP telah dikirimkan ke email Anda dan berlaku 5 menit.".to_string(),
                data: Some(serde_json::json!({
                    "email": owner.2,
                    "is_2fa": true,
                })),
            }),
        );
    }

    let paket_str = owner.4.clone().unwrap_or_else(|| "free".to_string());
    let paket_enum = match paket_str.as_str() {
        "enterprise" => PaketLangganan::Enterprise,
        "pro" => PaketLangganan::Pro,
        _ => PaketLangganan::Free,
    };

    let token = match generate_token(
        &owner.2,
        owner.0 as i64,
        "owner",
        owner.0 as i64,
        Some(paket_str),
        &state.jwt_secret,
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("Gagal membuat token login owner: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<serde_json::Value> {
                    status: "error".to_string(),
                    message: "Gagal membuat sesi login. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            );
        }
    };

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Login Owner berhasil.".to_string(),
            data: match serde_json::to_value(OwnerAuthResponse {
                token,
                owner_id: owner.0 as i64,
                nama: owner.1,
                email: owner.2,
                nama_bisnis: owner.8.unwrap_or_else(|| "Grup Bisnis".to_string()),
                paket: paket_enum,
                kuota_unit_usaha: owner.6.unwrap_or(5),
                sisa_kuota_ai: owner.7.unwrap_or(250),
            }) {
                Ok(val) => Some(val),
                Err(e) => {
                    tracing::error!("Gagal serialisasi OwnerAuthResponse: {}", e);
                    None
                }
            },
        }),
    )
}

// 2b. RESEND / REQUEST OTP OWNER (Terlindungi rate-limit, cooldown OTP, & respons anti-enumerasi seragam)
pub async fn resend_owner_otp(
    State(state): State<Arc<AppState>>,
    ClientIp(client_ip): ClientIp,
    Json(payload): Json<ResendOtpRequest>,
) -> impl IntoResponse {
    let account_key = payload.email.trim().to_lowercase();
    if !account_key.contains('@') || account_key.len() < 5 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Format alamat email tidak valid.".to_string(),
                data: None,
            }),
        );
    }

    let Some(password) = payload
        .password
        .as_deref()
        .map(str::trim)
        .filter(|pw| !pw.is_empty())
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Kata sandi wajib disertakan untuk mengirim ulang kode OTP.".to_string(),
                data: None,
            }),
        );
    };

    if !limit_auth(&state, "owner-otp-resend", &client_ip, &account_key) {
        return too_many_requests::<serde_json::Value>();
    }

    let owner_row = sqlx::query_as::<_, (i32, String, String, String, Option<bool>, bool)>(
        "SELECT id, nama, email, password_hash, is_2fa_active, aktif
         FROM users
         WHERE LOWER(email) = LOWER($1) AND role = 'owner' AND (aktif = true OR otp_code IS NOT NULL)",
    )
    .bind(&account_key)
    .fetch_optional(&state.db)
    .await;

    if let Ok(Some((owner_id, nama, email, password_hash, is_2fa_opt, aktif))) = owner_row {
        let password_ok =
            verify_password_async(password.to_string(), password_hash.clone()).await;
        let needs_otp = is_2fa_opt.unwrap_or(true) || !aktif;
        if password_ok && needs_otp {
            if !state.rate_limiter.cooldown(
                &format!("owner-otp:akun:{account_key}"),
                state.auth_config.otp_cooldown,
            ) {
                return too_many_requests::<serde_json::Value>();
            }
            let otp_code = crate::email::generate_dynamic_otp();
            let expires_at = Utc::now() + Duration::minutes(5);
            if sqlx::query(
                "UPDATE users SET otp_code = $1, otp_expires_at = $2, otp_attempts = 0 WHERE id = $3",
            )
            .bind(&otp_code)
            .bind(expires_at.naive_utc())
            .bind(owner_id)
            .execute(&state.db)
            .await
            .is_ok()
            {
                tokio::spawn(async move {
                    if let Err(e) = crate::email::send_otp_email(&email, &nama, &otp_code).await {
                        tracing::error!("❌ Gagal mengirimkan ulang email OTP ke {}: {}", email, e);
                    }
                });
            }
        }
    }

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "require_2fa".to_string(),
            message:
                "Jika akun terdaftar dan memerlukan verifikasi, kode OTP baru telah dikirimkan ke email Anda."
                    .to_string(),
            data: Some(serde_json::json!({
                "email": account_key,
                "is_2fa": true,
            })),
        }),
    )
}

// 3. VERIFIKASI 2FA OWNER (Memverifikasi kecocokan OTP dengan secret di database)
pub async fn verify_owner_2fa(
    State(state): State<Arc<AppState>>,
    ClientIp(client_ip): ClientIp,
    Json(payload): Json<Verify2FARequest>,
) -> impl IntoResponse {
    let account_key = payload.email.trim().to_lowercase();
    if !limit_auth(&state, "owner-otp-verifikasi", &client_ip, &account_key) {
        return too_many_requests::<OwnerAuthResponse>();
    }

    // Ambil data secret 2FA dari tabel PostgreSQL `users` (termasuk akun owner baru yang menunggu aktivasi OTP)
    let owner_row = sqlx::query_as::<
        _,
        (
            i32,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<i32>,
            Option<i32>,
            Option<String>,
        ),
    >(
        "SELECT id, nama, email, password_hash, tier, secret_2fa, kuota_unit_usaha, sisa_kuota_ai, nama_perusahaan
         FROM users
         WHERE LOWER(email) = LOWER($1) AND role = 'owner' AND (aktif = true OR otp_code IS NOT NULL)",
    )
    .bind(&account_key)
    .fetch_optional(&state.db)
    .await;

    let owner = match owner_row {
        Ok(Some(o)) => o,
        _ => {
            // Dummy bcrypt untuk menyamakan latensi dan mencegah timing-based account enumeration
            let _ = verify_password_async(
                payload.password.clone(),
                "$2b$12$OSmJoG1ewQ0v//oLU/QkF.ZDZO88qkBvK9IoKtebEH4ia4GgHUN6y".to_string(),
            )
            .await;
            return (
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Email atau kata sandi tidak cocok.".to_string(),
                    data: None,
                }),
            );
        }
    };

    if !verify_password_async(payload.password.clone(), owner.3.clone()).await {
        audit_auth_failure(
            &state,
            owner.0,
            &owner.2,
            "owner",
            "otp_verifikasi_gagal",
            "kredensial tidak cocok",
        )
        .await;
        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::<OwnerAuthResponse> {
                status: "error".to_string(),
                message: "Email atau kata sandi tidak cocok.".to_string(),
                data: None,
            }),
        );
    }

    // Kunci baris user dalam transaksi atomik (mencegah paralel brute-force & replay OTP)
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi verifikasi 2FA: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Gagal memverifikasi kode OTP. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            );
        }
    };

    // Ambil data OTP dinamis, masa kedaluwarsa, dan jumlah percobaan secara terkunci
    let otp_row =
        sqlx::query_as::<_, (Option<String>, Option<chrono::NaiveDateTime>, Option<i32>)>(
            "SELECT otp_code, otp_expires_at, otp_attempts FROM users WHERE id = $1 FOR UPDATE",
        )
        .bind(owner.0)
        .fetch_optional(&mut *tx)
        .await
        .unwrap_or(None);

    // Tidak ada fallback ke secret statis: OTP harus berasal dari login terbaru.
    let (db_otp, db_expires, attempts) = match otp_row {
        Some((Some(code), Some(exp), attempts)) => (code, exp, attempts.unwrap_or(0)),
        _ => {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Tidak ada kode OTP aktif. Silakan login ulang untuk mendapatkan kode OTP baru.".to_string(),
                    data: None,
                }),
            );
        }
    };

    const MAX_OTP_ATTEMPTS: i32 = 5;
    if attempts >= MAX_OTP_ATTEMPTS {
        let _ =
            sqlx::query("UPDATE users SET otp_code = NULL, otp_expires_at = NULL WHERE id = $1")
                .bind(owner.0)
                .execute(&mut *tx)
                .await;
        let _ = tx.commit().await;
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ApiResponse::<OwnerAuthResponse> {
                status: "error".to_string(),
                message: "Terlalu banyak percobaan kode OTP. Silakan login ulang untuk meminta kode baru.".to_string(),
                data: None,
            }),
        );
    }

    // Validasi kedaluwarsa OTP (5 menit)
    if Utc::now().naive_utc() > db_expires {
        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::<OwnerAuthResponse> {
                status: "error".to_string(),
                message:
                    "Kode OTP telah kedaluwarsa. Silakan login ulang untuk meminta kode OTP baru."
                        .to_string(),
                data: None,
            }),
        );
    }

    // Validasi kecocokan kode OTP dengan perbandingan waktu-konstan
    if !constant_time_eq(payload.code_otp.trim(), db_otp.trim()) {
        let new_attempts = attempts + 1;
        if new_attempts >= MAX_OTP_ATTEMPTS {
            // Kunci OTP setelah batas percobaan tercapai
            let _ = sqlx::query(
                "UPDATE users SET otp_code = NULL, otp_expires_at = NULL, otp_attempts = $1 WHERE id = $2",
            )
            .bind(new_attempts)
            .bind(owner.0)
            .execute(&mut *tx)
            .await;
            let _ = tx.commit().await;
            audit_auth_failure(
                &state,
                owner.0,
                &owner.2,
                "owner",
                "otp_verifikasi_gagal",
                "kode otp tidak cocok (batas tercapai)",
            )
            .await;
            return (
                StatusCode::TOO_MANY_REQUESTS,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Terlalu banyak percobaan kode OTP. Silakan login ulang untuk meminta kode baru.".to_string(),
                    data: None,
                }),
            );
        }

        let _ = sqlx::query("UPDATE users SET otp_attempts = $1 WHERE id = $2")
            .bind(new_attempts)
            .bind(owner.0)
            .execute(&mut *tx)
            .await;
        let _ = tx.commit().await;
        audit_auth_failure(
            &state,
            owner.0,
            &owner.2,
            "owner",
            "otp_verifikasi_gagal",
            "kode otp tidak cocok",
        )
        .await;

        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::<OwnerAuthResponse> {
                status: "error".to_string(),
                message: format!(
                    "Kode OTP tidak cocok. Sisa percobaan: {}.",
                    MAX_OTP_ATTEMPTS - new_attempts
                ),
                data: None,
            }),
        );
    }

    // Hanguskan OTP setelah berhasil dipakai (atomik dalam transaksi -> mencegah replay attack paralel)
    let consumed = sqlx::query(
        "UPDATE users
         SET otp_code = NULL, otp_expires_at = NULL, otp_attempts = 0, aktif = true
         WHERE id = $1 AND otp_code IS NOT NULL",
    )
    .bind(owner.0)
    .execute(&mut *tx)
    .await;

    match consumed {
        Ok(res) if res.rows_affected() == 1 => {
            if let Err(e) = tx.commit().await {
                state.metrics.inc_db_error();
                tracing::error!("Gagal commit verifikasi 2FA: {}", e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<OwnerAuthResponse> {
                        status: "error".to_string(),
                        message: "Gagal menyelesaikan verifikasi 2FA.".to_string(),
                        data: None,
                    }),
                );
            }
        }
        _ => {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Kode OTP sudah digunakan atau tidak lagi aktif.".to_string(),
                    data: None,
                }),
            );
        }
    }

    let paket_str = owner.4.clone().unwrap_or_else(|| "free".to_string());
    let token = match generate_token(
        &owner.2,
        owner.0 as i64,
        "owner",
        owner.0 as i64,
        Some(paket_str.clone()),
        &state.jwt_secret,
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("Gagal membuat token 2FA owner: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Gagal membuat sesi login. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            );
        }
    };

    let paket_enum = match paket_str.as_str() {
        "enterprise" => PaketLangganan::Enterprise,
        "pro" => PaketLangganan::Pro,
        _ => PaketLangganan::Free,
    };

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Verifikasi 2FA berhasil! Kredensial telah diverifikasi secara kriptografis."
                .to_string(),
            data: Some(OwnerAuthResponse {
                token,
                owner_id: owner.0 as i64,
                nama: owner.1,
                email: owner.2,
                nama_bisnis: owner.8.unwrap_or_else(|| "Grup Bisnis".to_string()),
                paket: paket_enum,
                kuota_unit_usaha: owner.6.unwrap_or(5),
                sisa_kuota_ai: owner.7.unwrap_or(250),
            }),
        }),
    )
}

// 4. UPGRADE PAKET OWNER (Wajib Token Owner & Otorisasi Billing Terverifikasi)
pub async fn upgrade_owner_tier(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    headers: HeaderMap,
    Json(payload): Json<UpgradeTierRequest>,
) -> impl IntoResponse {
    if claims.role != "owner" {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<OwnerAuthResponse> {
                status: "error".to_string(),
                message: "Hanya Owner yang berhak melakukan upgrade paket langganan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let billing_authorized = match state.billing_admin_secret.as_deref() {
        Some(expected) => headers
            .get("x-billing-token")
            .and_then(|v| v.to_str().ok())
            .map(|provided| constant_time_eq(provided.trim(), expected))
            .unwrap_or(false),
        None => false,
    };

    if !billing_authorized && !state.allow_self_serve_tier_upgrade {
        return (
            StatusCode::PAYMENT_REQUIRED,
            Json(ApiResponse::<OwnerAuthResponse> {
                status: "error".to_string(),
                message: "Upgrade paket memerlukan verifikasi pembayaran/billing yang sah.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let (tier_str, kuota_unit, kuota_ai) = match payload.paket_baru {
        PaketLangganan::Free => ("free", 2, 20),
        PaketLangganan::Pro => ("pro", 5, 250),
        PaketLangganan::Enterprise => ("enterprise", 999, 99999),
    };

    // Update permanen di PostgreSQL dan verifikasi hasilnya
    let updated: Result<Option<(String, String, Option<String>)>, sqlx::Error> = sqlx::query_as(
        "UPDATE users
         SET tier = $1, kuota_unit_usaha = $2, sisa_kuota_ai = $3
         WHERE id = $4 AND role = 'owner'
         RETURNING nama, email, nama_perusahaan",
    )
    .bind(tier_str)
    .bind(kuota_unit)
    .bind(kuota_ai)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await;

    let (nama, email, nama_bisnis) = match updated {
        Ok(Some(row)) => row,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Akun Owner tidak ditemukan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        Err(err) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memperbarui tier owner #{}: {}", claims.owner_id, err);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<OwnerAuthResponse> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui paket langganan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, 'owner', 'UPGRADE_TIER', 'billing', $3, $4, now())",
    )
    .bind(claims.owner_id as i32)
    .bind(&email)
    .bind(format!("owner#{}", claims.owner_id))
    .bind(format!(
        "Paket diperbarui ke {} (kuota_unit={}, kuota_ai={})",
        tier_str, kuota_unit, kuota_ai
    ))
    .execute(&state.db)
    .await;

    let new_token = generate_token(
        &email,
        claims.user_id,
        "owner",
        claims.owner_id,
        Some(tier_str.to_string()),
        &state.jwt_secret,
    )
    .unwrap_or_default();

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: format!(
                "Paket Owner berhasil di-upgrade ke {:?} dan tersimpan di PostgreSQL.",
                payload.paket_baru
            ),
            data: Some(OwnerAuthResponse {
                token: new_token,
                owner_id: claims.owner_id,
                nama,
                email,
                nama_bisnis: nama_bisnis.unwrap_or_else(|| "Grup Bisnis".to_string()),
                paket: payload.paket_baru,
                kuota_unit_usaha: kuota_unit,
                sisa_kuota_ai: kuota_ai,
            }),
        }),
    )
        .into_response()
}

// 5. LOGIN KARYAWAN (Validasi dari tabel PostgreSQL `users` & `user_units`)
pub async fn login_karyawan(
    State(state): State<Arc<AppState>>,
    ClientIp(client_ip): ClientIp,
    headers: HeaderMap,
    Json(payload): Json<LoginKaryawanRequest>,
) -> impl IntoResponse {
    let account_key = payload.email.trim().to_lowercase();
    if !limit_auth(&state, "karyawan-login", &client_ip, &account_key) {
        return too_many_requests::<KaryawanAuthResponse>();
    }

    let client_platform = headers
        .get("x-client-platform")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("app");

    let user_row = sqlx::query_as::<_, (i32, Option<i32>, String, String, String, String, bool)>(
        "SELECT id, owner_id, nama, email, password_hash, role, aktif
         FROM users
         WHERE LOWER(email) = LOWER($1) AND role != 'owner'",
    )
    .bind(&payload.email)
    .fetch_optional(&state.db)
    .await;

    let karyawan = match user_row {
        Ok(Some(k)) => k,
        _ => {
            let _ = verify_password_async(
                payload.password.clone(),
                "$2b$12$OSmJoG1ewQ0v//oLU/QkF.ZDZO88qkBvK9IoKtebEH4ia4GgHUN6y".to_string(),
            )
            .await;
            return (
                StatusCode::UNAUTHORIZED,
                Json(ApiResponse::<KaryawanAuthResponse> {
                    status: "error".to_string(),
                    message: "Email atau kata sandi tidak cocok.".to_string(),
                    data: None,
                }),
            );
        }
    };

    // Verifikasi password terlebih dahulu agar percobaan tanpa kredensial sah tidak membocorkan peran atau status akun
    if !verify_password_async(payload.password.clone(), karyawan.4.clone()).await {
        if let Some(owner_id) = karyawan.1 {
            audit_auth_failure(
                &state,
                owner_id,
                &karyawan.3,
                &karyawan.5,
                "login_gagal",
                "kredensial tidak cocok",
            )
            .await;
        }
        return (
            StatusCode::UNAUTHORIZED,
            Json(ApiResponse::<KaryawanAuthResponse> {
                status: "error".to_string(),
                message: "Email atau kata sandi tidak cocok.".to_string(),
                data: None,
            }),
        );
    }

    if !karyawan.6 {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<KaryawanAuthResponse> {
                status: "error".to_string(),
                message: "Akun karyawan telah dinonaktifkan oleh Owner.".to_string(),
                data: None,
            }),
        );
    }

    let normalized_role = if karyawan.5 == "admin_gudang" {
        "kepala_gudang"
    } else {
        karyawan.5.as_str()
    };

    let role_enum = match normalized_role {
        "manager" => crate::models::PeranPengguna::Manager,
        "kasir" => crate::models::PeranPengguna::Kasir,
        "kepala_gudang" => crate::models::PeranPengguna::KepalaGudang,
        _ => {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<KaryawanAuthResponse> {
                    status: "error".to_string(),
                    message: "Peran akun ini sudah tidak aktif atau tidak didukung.".to_string(),
                    data: None,
                }),
            );
        }
    };

    // Platform guard: Web hanya untuk Owner, Manager, dan Kepala Gudang
    if client_platform == "web" && normalized_role != "manager" && normalized_role != "kepala_gudang" {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<KaryawanAuthResponse> {
                status: "error".to_string(),
                message: "Portal Web dikhususkan untuk Manajemen (Owner, Manajer, Kepala Gudang). Staf Kasir silakan login melalui Aplikasi Desktop atau POS.".to_string(),
                data: None,
            }),
        );
    }

    // Ambil unit yang diizinkan untuk karyawan ini
    let unit_akses_ids: Vec<i64> =
        sqlx::query_scalar("SELECT unit_id::bigint FROM user_units WHERE user_id = $1")
            .bind(karyawan.0)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();

    // Jika karyawan memilih unit, validasi apakah ia memiliki hak akses ke unit tersebut
    if let Some(unit_id) = payload.unit_id_pilihan {
        if !unit_akses_ids.contains(&unit_id) {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<KaryawanAuthResponse> {
                    status: "error".to_string(),
                    message: "Anda tidak memiliki hak akses ke unit usaha yang dipilih."
                        .to_string(),
                    data: None,
                }),
            );
        }
    }

    let target_owner_id = match karyawan.1 {
        Some(oid) => oid as i64,
        None => {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<KaryawanAuthResponse> {
                    status: "error".to_string(),
                    message: "Akun karyawan ini tidak terasosiasi dengan pemilik bisnis (owner)."
                        .to_string(),
                    data: None,
                }),
            );
        }
    };

    let token = match generate_token(
        &karyawan.3,
        karyawan.0 as i64,
        normalized_role,
        target_owner_id,
        None,
        &state.jwt_secret,
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!("Gagal membuat token login karyawan: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<KaryawanAuthResponse> {
                    status: "error".to_string(),
                    message: "Gagal membuat sesi login. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            );
        }
    };

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: format!("Login berhasil sebagai {}", karyawan.5),
            data: Some(KaryawanAuthResponse {
                token,
                karyawan_id: karyawan.0 as i64,
                nama: karyawan.2,
                email: karyawan.3,
                peran: role_enum,
                owner_id: target_owner_id,
                unit_akses_ids,
            }),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue};

    #[test]
    fn test_generate_and_extract_jwt_claims() {
        let secret = "test_secret_key_for_unit_testing_1234567890";
        let token = generate_token(
            "owner@example.com",
            10,
            "owner",
            10,
            Some("pro".to_string()),
            secret,
        )
        .expect("token harus berhasil dibuat");

        let mut headers = HeaderMap::new();
        headers.insert(
            "Authorization",
            HeaderValue::from_str(&format!("Bearer {}", token)).unwrap(),
        );

        let claims = require_claims(&headers, secret).expect("claims harus valid");
        assert_eq!(claims.sub, "owner@example.com");
        assert_eq!(claims.user_id, 10);
        assert_eq!(claims.role, "owner");
        assert_eq!(claims.owner_id, 10);
        assert_eq!(claims.tier.as_deref(), Some("pro"));
        assert!(ensure_roles(&claims, &["owner", "manager"]).is_ok());
        assert!(ensure_roles(&claims, &["kasir"]).is_err());
    }

    #[test]
    fn test_require_claims_rejects_missing_or_invalid_token() {
        let secret = "test_secret_key_for_unit_testing_1234567890";
        let headers = HeaderMap::new();
        assert!(require_claims(&headers, secret).is_err());
    }
}
