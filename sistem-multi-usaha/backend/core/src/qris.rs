use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{Duration, Local, Utc};
use rand::seq::SliceRandom;
use rand::Rng;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use crate::auth::{ensure_roles, ensure_unit_access};
use crate::gobiz::{self, GoBizError};
use crate::models::{Claims, JenisTransaksi, TransaksiModel};
use crate::pos::{ensure_pos_ready_for_checkout, prepare_checkout_items};
use crate::qris_emv;
use crate::schemas::{ApiResponse, CheckoutItemRequest};
use crate::state::AppState;

const DEFAULT_EXPIRY_SECS: i64 = 300;
const MIN_EXPIRY_SECS: i64 = 60;
const MAX_EXPIRY_SECS: i64 = 900;
const OTP_COOLDOWN_SECS: i64 = 60;
const OTP_VALIDITY_SECS: i64 = 600;

// ==================== SCHEMAS QRIS & KONFIGURASI GOBIZ ====================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnitQrisConfigResponse {
    pub unit_id: i64,
    pub qris_configured: bool,
    pub qris_preview: Option<String>,
    pub gobiz_phone_masked: Option<String>,
    pub gobiz_merchant_id: Option<String>,
    pub gobiz_merchant_name: Option<String>,
    pub auth_status: String,
    pub poll_interval_secs: i32,
    pub last_error: Option<String>,
    pub last_polled_at: Option<String>,
    pub mock_mode: bool,
}

#[derive(Debug, Deserialize)]
pub struct UpdateUnitQrisConfigRequest {
    #[serde(default)]
    pub qris_static_string: Option<String>,
    #[serde(default)]
    pub gobiz_phone: Option<String>,
    #[serde(default)]
    pub poll_interval_secs: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub struct UploadQrisImageRequest {
    pub image_base64: String,
}

#[derive(Debug, Deserialize)]
pub struct VerifyGobizOtpRequest {
    pub otp_code: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginGobizEmailRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateQrisPaymentRequest {
    pub unit_id: i64,
    pub items: Vec<CheckoutItemRequest>,
    #[serde(default)]
    pub keterangan: Option<String>,
    #[serde(default)]
    pub customer_name: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub operation_mode: Option<String>,
    #[serde(default)]
    pub diskon_nominal: Option<f64>,
    #[serde(default)]
    pub expiry_seconds: Option<i64>,
    /// Jika false, QRIS dibuat dengan nominal persis (unique_code = 0) seperti fitur Tagih via QRIS GoPay Merchant.
    #[serde(default)]
    pub use_unique_code: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrisPaymentResponse {
    pub payment_code: String,
    pub unit_id: i64,
    pub base_amount: f64,
    pub unique_code: i32,
    pub total_amount: f64,
    pub qris_payload: String,
    pub status: String,
    pub auto_verify_enabled: bool,
    pub mock_mode: bool,
    pub gobiz_tx_id: Option<String>,
    pub confirmed_by: Option<String>,
    pub expires_at: String,
    pub remaining_seconds: i64,
    pub paid_at: Option<String>,
    pub trx_id: Option<i64>,
    pub transaksi: Option<TransaksiModel>,
}

#[derive(Debug, Serialize, Deserialize)]
struct CartSnapshot {
    items: serde_json::Value,
    diskon_nominal: String,
    customer_name: Option<String>,
    notes: Option<String>,
    keterangan: Option<String>,
    operation_mode: String,
}

fn generate_payment_code() -> String {
    let mut rng = rand::thread_rng();
    let suffix: u32 = rng.gen_range(100_000..=999_999);
    format!("QRIS-{}-{}", Utc::now().format("%Y%m%d%H%M%S"), suffix)
}

async fn unit_belongs_to_owner(state: &AppState, unit_id: i64, owner_id: i64) -> bool {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM business_units WHERE id = $1 AND owner_id = $2)",
    )
    .bind(unit_id as i32)
    .bind(owner_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false)
}

async fn load_unit_qris_config_response(
    state: &AppState,
    unit_id: i64,
    owner_id: i64,
) -> Result<UnitQrisConfigResponse, sqlx::Error> {
    let row: Option<(
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        i32,
        Option<String>,
        Option<chrono::NaiveDateTime>,
    )> = sqlx::query_as(
        "SELECT qris_static_string, gobiz_phone, gobiz_merchant_id, gobiz_merchant_name,
                auth_status, poll_interval_secs, last_error, last_polled_at
         FROM unit_gobiz_configs
         WHERE unit_id = $1 AND owner_id = $2",
    )
    .bind(unit_id as i32)
    .bind(owner_id as i32)
    .fetch_optional(&state.db)
    .await?;

    match row {
        Some((
            qris_static,
            phone,
            merchant_id,
            merchant_name,
            auth_status,
            poll_interval_secs,
            last_error,
            last_polled_at,
        )) => {
            let qris_configured = qris_static
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            Ok(UnitQrisConfigResponse {
                unit_id,
                qris_configured,
                qris_preview: qris_static
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(qris_emv::preview_qris),
                gobiz_phone_masked: phone
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(qris_emv::mask_phone),
                gobiz_merchant_id: merchant_id,
                gobiz_merchant_name: merchant_name,
                auth_status,
                poll_interval_secs,
                last_error,
                last_polled_at: last_polled_at.map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()),
                mock_mode: state.gobiz_mock_mode,
            })
        }
        None => Ok(UnitQrisConfigResponse {
            unit_id,
            qris_configured: false,
            qris_preview: None,
            gobiz_phone_masked: None,
            gobiz_merchant_id: None,
            gobiz_merchant_name: None,
            auth_status: "unconfigured".to_string(),
            poll_interval_secs: 6,
            last_error: None,
            last_polled_at: None,
            mock_mode: state.gobiz_mock_mode,
        }),
    }
}

// ==================== 1. ENDPOINT KONFIGURASI QRIS GOBIZ PER-UNIT ====================

pub async fn get_unit_qris_config(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
) -> impl IntoResponse {
    if let Err(err) = ensure_unit_access(&state, &claims, unit_id).await {
        return err;
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    match load_unit_qris_config_response(&state, unit_id, claims.owner_id).await {
        Ok(cfg) => (
            StatusCode::OK,
            Json(ApiResponse {
                status: "success".to_string(),
                message: "Konfigurasi QRIS GoBiz unit berhasil diambil.".to_string(),
                data: Some(cfg),
            }),
        )
            .into_response(),
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal membaca konfigurasi QRIS unit #{}: {}", unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Gagal membaca konfigurasi QRIS.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

pub async fn update_unit_qris_config(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
    Json(payload): Json<UpdateUnitQrisConfigRequest>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner"]) {
        return resp.into_response();
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let validated_qris = match payload
        .qris_static_string
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match qris_emv::validate_static_qris(raw) {
            Ok(valid) => Some(valid),
            Err(msg) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<UnitQrisConfigResponse> {
                        status: "error".to_string(),
                        message: msg,
                        data: None,
                    }),
                )
                    .into_response();
            }
        },
        None => None,
    };

    let normalized_phone = match payload
        .gobiz_phone
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => match gobiz::normalize_phone_id(raw) {
            Ok(p) => Some(p),
            Err(msg) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<UnitQrisConfigResponse> {
                        status: "error".to_string(),
                        message: msg,
                        data: None,
                    }),
                )
                    .into_response();
            }
        },
        None => None,
    };

    let poll_interval = payload.poll_interval_secs.unwrap_or(6).clamp(5, 60);

    // Cek apakah nomor HP berubah; jika berubah, reset sesi token GoBiz lama
    let existing_phone: Option<String> = sqlx::query_scalar(
        "SELECT gobiz_phone FROM unit_gobiz_configs WHERE unit_id = $1 AND owner_id = $2",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let phone_changed = match (&existing_phone, &normalized_phone) {
        (Some(old_p), Some(new_p)) => old_p != new_p,
        _ => false,
    };

    let upsert_res = if phone_changed {
        sqlx::query(
            "INSERT INTO unit_gobiz_configs
                (owner_id, unit_id, qris_static_string, gobiz_phone, poll_interval_secs, auth_status, updated_at)
             VALUES ($1, $2, $3, $4, $5, 'unconfigured', now())
             ON CONFLICT (unit_id) DO UPDATE SET
                qris_static_string = COALESCE(EXCLUDED.qris_static_string, unit_gobiz_configs.qris_static_string),
                gobiz_phone = EXCLUDED.gobiz_phone,
                poll_interval_secs = EXCLUDED.poll_interval_secs,
                access_token_enc = NULL,
                refresh_token_enc = NULL,
                otp_token_enc = NULL,
                gobiz_merchant_id = NULL,
                gobiz_merchant_name = NULL,
                auth_status = 'unconfigured',
                last_error = NULL,
                updated_at = now()",
        )
        .bind(claims.owner_id as i32)
        .bind(unit_id as i32)
        .bind(&validated_qris)
        .bind(&normalized_phone)
        .bind(poll_interval)
        .execute(&state.db)
        .await
    } else {
        sqlx::query(
            "INSERT INTO unit_gobiz_configs
                (owner_id, unit_id, qris_static_string, gobiz_phone, poll_interval_secs, updated_at)
             VALUES ($1, $2, $3, $4, $5, now())
             ON CONFLICT (unit_id) DO UPDATE SET
                qris_static_string = COALESCE(EXCLUDED.qris_static_string, unit_gobiz_configs.qris_static_string),
                gobiz_phone = COALESCE(EXCLUDED.gobiz_phone, unit_gobiz_configs.gobiz_phone),
                poll_interval_secs = EXCLUDED.poll_interval_secs,
                updated_at = now()",
        )
        .bind(claims.owner_id as i32)
        .bind(unit_id as i32)
        .bind(&validated_qris)
        .bind(&normalized_phone)
        .bind(poll_interval)
        .execute(&state.db)
        .await
    };

    if let Err(e) = upsert_res {
        state.metrics.inc_db_error();
        tracing::error!("Gagal menyimpan konfigurasi QRIS unit #{}: {}", unit_id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Gagal menyimpan konfigurasi QRIS.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, 'Update Konfigurasi QRIS', 'POS QRIS', $4, $5, now())",
    )
    .bind(claims.owner_id as i32)
    .bind(&claims.sub)
    .bind(&claims.role)
    .bind(format!("Unit #{}", unit_id))
    .bind(format!(
        "Memperbarui konfigurasi QRIS GoBiz (interval polling {} detik).",
        poll_interval
    ))
    .execute(&state.db)
    .await;

    match load_unit_qris_config_response(&state, unit_id, claims.owner_id).await {
        Ok(cfg) => (
            StatusCode::OK,
            Json(ApiResponse {
                status: "success".to_string(),
                message: "Konfigurasi QRIS GoBiz berhasil disimpan.".to_string(),
                data: Some(cfg),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Konfigurasi QRIS unit #{} gagal dimuat ulang: {}", unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Konfigurasi tersimpan tetapi gagal memuat ulang.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

/// Unggah gambar QRIS (PNG/JPG/WebP) dalam base64, decode kode QR di server, dan simpan ke konfigurasi unit.
pub async fn upload_unit_qris_image(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
    Json(payload): Json<UploadQrisImageRequest>,
) -> impl IntoResponse {
    use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};

    if let Err(resp) = ensure_roles(&claims, &["owner"]) {
        return resp.into_response();
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let raw_b64 = payload.image_base64.trim();
    let stripped_b64 = match raw_b64.split_once("base64,") {
        Some((_, after)) => after.trim(),
        None => raw_b64,
    };
    let clean_b64: String = stripped_b64
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();

    if clean_b64.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Gambar QRIS tidak boleh kosong.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let image_bytes = match BASE64.decode(&clean_b64) {
        Ok(b) => b,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Format data gambar base64 tidak valid.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let decode_res = tokio::task::spawn_blocking(move || {
        qris_emv::decode_qris_from_image_bytes(&image_bytes)
    })
    .await;

    let validated_qris = match decode_res {
        Ok(Ok(qris)) => qris,
        Ok(Err(msg)) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Gagal memproses gambar QRIS.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let merchant_name = qris_emv::extract_merchant_name(&validated_qris);

    let upsert_res = sqlx::query(
        "INSERT INTO unit_gobiz_configs
            (owner_id, unit_id, qris_static_string, poll_interval_secs, updated_at)
         VALUES ($1, $2, $3, 6, now())
         ON CONFLICT (unit_id) DO UPDATE SET
            qris_static_string = EXCLUDED.qris_static_string,
            updated_at = now()",
    )
    .bind(claims.owner_id as i32)
    .bind(unit_id as i32)
    .bind(&validated_qris)
    .execute(&state.db)
    .await;

    if let Err(e) = upsert_res {
        state.metrics.inc_db_error();
        tracing::error!("Gagal menyimpan QRIS dari gambar unit #{}: {}", unit_id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Gagal menyimpan QRIS ke database.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, 'Upload Gambar QRIS', 'POS QRIS', $4, $5, now())",
    )
    .bind(claims.owner_id as i32)
    .bind(&claims.sub)
    .bind(&claims.role)
    .bind(format!("Unit #{}", unit_id))
    .bind(match &merchant_name {
        Some(m) => format!("Mengunggah gambar QRIS cabang (Merchant: {}).", m),
        None => "Mengunggah gambar QRIS cabang.".to_string(),
    })
    .execute(&state.db)
    .await;

    match load_unit_qris_config_response(&state, unit_id, claims.owner_id).await {
        Ok(cfg) => (
            StatusCode::OK,
            Json(ApiResponse {
                status: "success".to_string(),
                message: match merchant_name {
                    Some(m) => format!(
                        "QRIS berhasil dibaca dari gambar (Merchant: {}) dan disimpan!",
                        m
                    ),
                    None => "QRIS berhasil dibaca dari gambar dan disimpan!".to_string(),
                },
                data: Some(cfg),
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Gagal memuat ulang konfigurasi QRIS unit #{}: {}", unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "QRIS tersimpan tetapi gagal memuat ulang konfigurasi.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

pub async fn request_gobiz_otp(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner"]) {
        return resp.into_response();
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let row: Option<(Option<String>, Option<i64>)> = sqlx::query_as(
        "SELECT gobiz_phone,
                CASE WHEN otp_requested_at IS NOT NULL
                     THEN EXTRACT(EPOCH FROM (now() - otp_requested_at))::BIGINT
                     ELSE NULL END
         FROM unit_gobiz_configs
         WHERE unit_id = $1 AND owner_id = $2",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let (phone_opt, secs_since_last) = match row {
        Some(r) => r,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Simpan nomor HP GoBiz terlebih dahulu sebelum meminta kode OTP."
                        .to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let Some(phone) = phone_opt.filter(|s| !s.trim().is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Nomor HP GoBiz belum diisi pada unit usaha ini.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if !state.gobiz_mock_mode {
        if let Some(elapsed) = secs_since_last {
            if (0..OTP_COOLDOWN_SECS).contains(&elapsed) {
                return (
                    StatusCode::TOO_MANY_REQUESTS,
                    Json(ApiResponse::<UnitQrisConfigResponse> {
                        status: "error".to_string(),
                        message: format!(
                            "Tunggu {} detik sebelum meminta kode OTP SMS kembali.",
                            OTP_COOLDOWN_SECS - elapsed
                        ),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
    }

    let otp_result = match gobiz::request_otp(&phone, state.gobiz_mock_mode).await {
        Ok(res) => res,
        Err(err) => {
            let err_msg = err.to_string();
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs SET last_error = $1, updated_at = now() WHERE unit_id = $2",
            )
            .bind(&err_msg)
            .bind(unit_id as i32)
            .execute(&state.db)
            .await;
            return (
                StatusCode::BAD_GATEWAY,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: err_msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let otp_token_enc = match otp_result.otp_token.as_deref() {
        Some(tok) => match qris_emv::encrypt_secret(tok, &state.gobiz_encryption_key) {
            Ok(enc) => Some(enc),
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<UnitQrisConfigResponse> {
                        status: "error".to_string(),
                        message: e,
                        data: None,
                    }),
                )
                    .into_response();
            }
        },
        None => None,
    };

    let _ = sqlx::query(
        "UPDATE unit_gobiz_configs
         SET otp_token_enc = $1,
             otp_requested_at = now(),
             auth_status = 'otp_pending',
             last_error = NULL,
             updated_at = now()
         WHERE unit_id = $2 AND owner_id = $3",
    )
    .bind(&otp_token_enc)
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .execute(&state.db)
    .await;

    let cfg = load_unit_qris_config_response(&state, unit_id, claims.owner_id)
        .await
        .ok();
    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: otp_result.message,
            data: cfg,
        }),
    )
        .into_response()
}

pub async fn verify_gobiz_otp(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
    Json(payload): Json<VerifyGobizOtpRequest>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner"]) {
        return resp.into_response();
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let rate_key = format!("gobiz-otp-verify:{}:{}", claims.owner_id, unit_id);
    if !state
        .rate_limiter
        .allow(&rate_key, 5, std::time::Duration::from_secs(900))
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Terlalu banyak percobaan verifikasi OTP GoBiz. Coba lagi nanti."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let row: Option<(Option<String>, Option<String>, Option<i64>, String)> = sqlx::query_as(
        "SELECT gobiz_phone, otp_token_enc,
                CASE WHEN otp_requested_at IS NOT NULL
                     THEN EXTRACT(EPOCH FROM (now() - otp_requested_at))::BIGINT
                     ELSE NULL END,
                auth_status
         FROM unit_gobiz_configs
         WHERE unit_id = $1 AND owner_id = $2",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let (phone_opt, otp_token_enc_opt, otp_age, auth_status) = match row {
        Some(r) => r,
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Konfigurasi GoBiz unit belum ditemukan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    if auth_status != "otp_pending" {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Tidak ada permintaan OTP GoBiz yang aktif. Minta OTP terlebih dahulu."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let Some(phone) = phone_opt.filter(|s| !s.trim().is_empty()) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Nomor HP GoBiz belum diisi.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if let Some(age) = otp_age {
        if age > OTP_VALIDITY_SECS {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: "Sesi OTP sudah kedaluwarsa. Silakan minta kode OTP baru.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    let otp_token_plain = match otp_token_enc_opt {
        Some(enc) => qris_emv::decrypt_secret(&enc, &state.gobiz_encryption_key).ok(),
        None => None,
    };

    let token_set = match gobiz::verify_otp(
        &phone,
        &payload.otp_code,
        otp_token_plain.as_deref(),
        state.gobiz_mock_mode,
    )
    .await
    {
        Ok(ts) => ts,
        Err(err) => {
            let status_code = match err {
                GoBizError::InvalidInput(_) => StatusCode::BAD_REQUEST,
                GoBizError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
                GoBizError::Upstream(_) => StatusCode::BAD_GATEWAY,
            };
            let msg = err.to_string();
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs SET last_error = $1, updated_at = now() WHERE unit_id = $2",
            )
            .bind(&msg)
            .bind(unit_id as i32)
            .execute(&state.db)
            .await;
            return (
                status_code,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let merchants = match gobiz::fetch_merchants(
        &state.http,
        &token_set.access_token,
        state.gobiz_mock_mode,
    )
    .await
    {
        Ok(list) => list,
        Err(err) => {
            let msg = err.to_string();
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs SET last_error = $1, updated_at = now() WHERE unit_id = $2",
            )
            .bind(&msg)
            .bind(unit_id as i32)
            .execute(&state.db)
            .await;
            return (
                StatusCode::BAD_GATEWAY,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let primary = &merchants[0];

    let access_enc =
        match qris_emv::encrypt_secret(&token_set.access_token, &state.gobiz_encryption_key) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<UnitQrisConfigResponse> {
                        status: "error".to_string(),
                        message: e,
                        data: None,
                    }),
                )
                    .into_response();
            }
        };

    let refresh_enc = token_set
        .refresh_token
        .as_deref()
        .and_then(|rt| qris_emv::encrypt_secret(rt, &state.gobiz_encryption_key).ok());

    let update_res = sqlx::query(
        "UPDATE unit_gobiz_configs
         SET access_token_enc = $1,
             refresh_token_enc = $2,
             otp_token_enc = NULL,
             gobiz_merchant_id = $3,
             gobiz_merchant_name = $4,
             auth_status = 'connected',
             last_error = NULL,
             updated_at = now()
         WHERE unit_id = $5 AND owner_id = $6",
    )
    .bind(&access_enc)
    .bind(&refresh_enc)
    .bind(&primary.id)
    .bind(&primary.name)
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .execute(&state.db)
    .await;

    if let Err(e) = update_res {
        state.metrics.inc_db_error();
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: format!("Gagal menyimpan sesi GoBiz ke database: {}", e),
                data: None,
            }),
        )
            .into_response();
    }

    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, 'Hubungkan Akun GoBiz', 'POS QRIS', $4, $5, now())",
    )
    .bind(claims.owner_id as i32)
    .bind(&claims.sub)
    .bind(&claims.role)
    .bind(format!("Unit #{}", unit_id))
    .bind(format!(
        "Akun GoBiz berhasil terhubung ke merchant {} (ID: {}).",
        primary.name, primary.id
    ))
    .execute(&state.db)
    .await;

    state.qris_watcher_notify.notify_one();

    let cfg = load_unit_qris_config_response(&state, unit_id, claims.owner_id)
        .await
        .ok();
    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: format!(
                "Akun GoBiz berhasil terhubung ke merchant '{}' ({}).",
                primary.name, primary.id
            ),
            data: cfg,
        }),
    )
        .into_response()
}

/// Login langsung akun GoBiz menggunakan Email & Password (tanpa OTP SMS).
pub async fn login_gobiz_email(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
    Json(payload): Json<LoginGobizEmailRequest>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner"]) {
        return resp.into_response();
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let rate_key = format!("gobiz-email-login:{}:{}", claims.owner_id, unit_id);
    if !state
        .rate_limiter
        .allow(&rate_key, 5, std::time::Duration::from_secs(900))
    {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Terlalu banyak percobaan login GoBiz. Coba lagi beberapa menit lagi."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let token_set = match gobiz::login_with_email(
        &payload.email,
        &payload.password,
        state.gobiz_mock_mode,
    )
    .await
    {
        Ok(ts) => ts,
        Err(err) => {
            let status_code = match err {
                GoBizError::InvalidInput(_) => StatusCode::BAD_REQUEST,
                GoBizError::Unauthorized(_) => StatusCode::UNAUTHORIZED,
                GoBizError::Upstream(_) => StatusCode::BAD_GATEWAY,
            };
            let msg = err.to_string();
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs SET last_error = $1, updated_at = now() WHERE unit_id = $2",
            )
            .bind(&msg)
            .bind(unit_id as i32)
            .execute(&state.db)
            .await;
            return (
                status_code,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let merchants = match gobiz::fetch_merchants(
        &state.http,
        &token_set.access_token,
        state.gobiz_mock_mode,
    )
    .await
    {
        Ok(list) => list,
        Err(err) => {
            let msg = err.to_string();
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs SET last_error = $1, updated_at = now() WHERE unit_id = $2",
            )
            .bind(&msg)
            .bind(unit_id as i32)
            .execute(&state.db)
            .await;
            return (
                StatusCode::BAD_GATEWAY,
                Json(ApiResponse::<UnitQrisConfigResponse> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let primary = &merchants[0];

    let access_enc =
        match qris_emv::encrypt_secret(&token_set.access_token, &state.gobiz_encryption_key) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<UnitQrisConfigResponse> {
                        status: "error".to_string(),
                        message: e,
                        data: None,
                    }),
                )
                    .into_response();
            }
        };

    let refresh_enc = token_set
        .refresh_token
        .as_deref()
        .and_then(|rt| qris_emv::encrypt_secret(rt, &state.gobiz_encryption_key).ok());

    let upsert_res = sqlx::query(
        "INSERT INTO unit_gobiz_configs
            (owner_id, unit_id, access_token_enc, refresh_token_enc, otp_token_enc,
             gobiz_merchant_id, gobiz_merchant_name, auth_status, last_error, poll_interval_secs, updated_at)
         VALUES ($1, $2, $3, $4, NULL, $5, $6, 'connected', NULL, 6, now())
         ON CONFLICT (unit_id) DO UPDATE SET
            access_token_enc = EXCLUDED.access_token_enc,
            refresh_token_enc = EXCLUDED.refresh_token_enc,
            otp_token_enc = NULL,
            gobiz_merchant_id = EXCLUDED.gobiz_merchant_id,
            gobiz_merchant_name = EXCLUDED.gobiz_merchant_name,
            auth_status = 'connected',
            last_error = NULL,
            updated_at = now()",
    )
    .bind(claims.owner_id as i32)
    .bind(unit_id as i32)
    .bind(&access_enc)
    .bind(&refresh_enc)
    .bind(&primary.id)
    .bind(&primary.name)
    .execute(&state.db)
    .await;

    if let Err(e) = upsert_res {
        state.metrics.inc_db_error();
        tracing::error!("Gagal menyimpan sesi GoBiz (email) unit #{}: {}", unit_id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Gagal menyimpan sesi GoBiz ke database.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, 'Hubungkan Akun GoBiz (Email)', 'POS QRIS', $4, $5, now())",
    )
    .bind(claims.owner_id as i32)
    .bind(&claims.sub)
    .bind(&claims.role)
    .bind(format!("Unit #{}", unit_id))
    .bind(format!(
        "Akun GoBiz berhasil terhubung via Email ke merchant {} (ID: {}).",
        primary.name, primary.id
    ))
    .execute(&state.db)
    .await;

    state.qris_watcher_notify.notify_one();

    let cfg = load_unit_qris_config_response(&state, unit_id, claims.owner_id)
        .await
        .ok();
    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: format!(
                "Akun GoBiz berhasil terhubung ke merchant '{}' ({}).",
                primary.name, primary.id
            ),
            data: cfg,
        }),
    )
        .into_response()
}

pub async fn disconnect_gobiz(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner"]) {
        return resp.into_response();
    }
    if !unit_belongs_to_owner(&state, unit_id, claims.owner_id).await {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<UnitQrisConfigResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let _ = sqlx::query(
        "UPDATE unit_gobiz_configs
         SET access_token_enc = NULL,
             refresh_token_enc = NULL,
             otp_token_enc = NULL,
             gobiz_merchant_id = NULL,
             gobiz_merchant_name = NULL,
             auth_status = 'unconfigured',
             last_error = NULL,
             updated_at = now()
         WHERE unit_id = $1 AND owner_id = $2",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .execute(&state.db)
    .await;

    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, 'Putuskan Akun GoBiz', 'POS QRIS', $4, 'Koneksi token GoBiz unit diputuskan oleh Owner.', now())",
    )
    .bind(claims.owner_id as i32)
    .bind(&claims.sub)
    .bind(&claims.role)
    .bind(format!("Unit #{}", unit_id))
    .execute(&state.db)
    .await;

    let cfg = load_unit_qris_config_response(&state, unit_id, claims.owner_id)
        .await
        .ok();
    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Koneksi akun GoBiz untuk unit ini berhasil diputuskan.".to_string(),
            data: cfg,
        }),
    )
        .into_response()
}

// ==================== 2. ENDPOINT SESI PEMBAYARAN QRIS KASIR ====================

fn extract_stock_requirements_from_snapshot(
    snapshot_val: &serde_json::Value,
) -> std::collections::BTreeMap<i64, i32> {
    let mut map = std::collections::BTreeMap::new();
    let Some(items) = snapshot_val.get("items").and_then(|v| v.as_array()) else {
        return map;
    };
    for item in items {
        let pid = item.get("product_id").and_then(|v| v.as_i64()).unwrap_or(0);
        if pid <= 0 {
            continue;
        }
        let tipe = item
            .get("tipe")
            .and_then(|v| v.as_str())
            .unwrap_or("barang")
            .to_lowercase();
        if !matches!(tipe.as_str(), "barang" | "rental") {
            continue;
        }
        let qty = item.get("qty").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        if qty > 0 {
            let entry = map.entry(pid).or_insert(0);
            *entry = entry.saturating_add(qty);
        }
    }
    map
}

/// Melepaskan reservasi stok QRIS secara atomik & idempoten di dalam transaksi DB.
async fn release_qris_reservation_in_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    qris_id: i64,
    unit_id: i32,
    snapshot_val: &serde_json::Value,
) -> Result<(), sqlx::Error> {
    let cleared = sqlx::query(
        "UPDATE qris_payments
         SET stock_reserved = false
         WHERE id = $1 AND stock_reserved = true",
    )
    .bind(qris_id)
    .execute(&mut **tx)
    .await?;

    if cleared.rows_affected() != 1 {
        return Ok(());
    }

    let reqs = extract_stock_requirements_from_snapshot(snapshot_val);
    for (product_id, qty) in reqs {
        sqlx::query(
            "UPDATE inventories
             SET reserved_qty = GREATEST(reserved_qty - $1, 0)
             WHERE unit_id = $2 AND product_id = $3",
        )
        .bind(qty)
        .bind(unit_id)
        .bind(product_id as i32)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Menandai sesi QRIS pending yang kedaluwarsa menjadi `expired` sekaligus melepaskan reservasi stoknya.
async fn expire_stale_qris_payments(
    state: &AppState,
    unit_id_filter: Option<i32>,
    payment_code_filter: Option<&str>,
) {
    let Ok(mut tx) = state.db.begin().await else {
        return;
    };

    let rows: Vec<(i64, i32, serde_json::Value, bool)> = match (unit_id_filter, payment_code_filter)
    {
        (_, Some(code)) => sqlx::query_as(
            "SELECT id, unit_id, cart_snapshot, stock_reserved
             FROM qris_payments
             WHERE payment_code = $1 AND status = 'pending' AND expires_at <= now()
             FOR UPDATE SKIP LOCKED",
        )
        .bind(code)
        .fetch_all(&mut *tx)
        .await
        .unwrap_or_default(),
        (Some(uid), None) => sqlx::query_as(
            "SELECT id, unit_id, cart_snapshot, stock_reserved
             FROM qris_payments
             WHERE unit_id = $1 AND status = 'pending' AND expires_at <= now()
             ORDER BY id ASC
             FOR UPDATE SKIP LOCKED",
        )
        .bind(uid)
        .fetch_all(&mut *tx)
        .await
        .unwrap_or_default(),
        (None, None) => sqlx::query_as(
            "SELECT id, unit_id, cart_snapshot, stock_reserved
             FROM qris_payments
             WHERE status = 'pending' AND expires_at <= now()
             ORDER BY id ASC
             FOR UPDATE SKIP LOCKED",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap_or_default(),
    };

    for (qris_id, unit_id, snapshot_val, stock_reserved) in rows {
        if sqlx::query("UPDATE qris_payments SET status = 'expired' WHERE id = $1 AND status = 'pending'")
            .bind(qris_id)
            .execute(&mut *tx)
            .await
            .is_ok()
            && stock_reserved
        {
            let _ = release_qris_reservation_in_tx(&mut tx, qris_id, unit_id, &snapshot_val).await;
        }
    }

    let _ = tx.commit().await;
}

async fn build_qris_payment_response(
    state: &AppState,
    payment_code: &str,
) -> Result<Option<QrisPaymentResponse>, sqlx::Error> {
    let row: Option<(
        String,
        i32,
        i32,
        Decimal,
        i32,
        Decimal,
        String,
        String,
        Option<String>,
        Option<String>,
        i64,
        Option<chrono::NaiveDateTime>,
        Option<i32>,
        bool,
    )> = sqlx::query_as(
        "SELECT q.payment_code, q.owner_id, q.unit_id, q.base_amount, q.unique_code, q.total_amount,
                q.qris_payload, q.status, q.gobiz_tx_id, q.confirmed_by,
                EXTRACT(EPOCH FROM (q.expires_at - now()))::BIGINT AS remaining_seconds,
                q.paid_at, q.trx_id,
                COALESCE(c.auth_status = 'connected' AND c.gobiz_merchant_id IS NOT NULL, false) AS auto_verify
         FROM qris_payments q
         LEFT JOIN unit_gobiz_configs c ON c.unit_id = q.unit_id
         WHERE q.payment_code = $1",
    )
    .bind(payment_code)
    .fetch_optional(&state.db)
    .await?;

    let Some((
        code,
        owner_id,
        unit_id,
        base_amount,
        unique_code,
        total_amount,
        qris_payload,
        status,
        gobiz_tx_id,
        confirmed_by,
        remaining_raw,
        paid_at,
        trx_id_opt,
        auto_verify,
    )) = row
    else {
        return Ok(None);
    };

    let remaining_seconds = remaining_raw.max(0);
    let expires_at_utc = (Utc::now() + Duration::seconds(remaining_seconds)).to_rfc3339();

    let transaksi = if let Some(tid) = trx_id_opt {
        let trx_row: Option<(String, Decimal, String, chrono::NaiveDateTime, Option<String>)> =
            sqlx::query_as(
                "SELECT u.nama, t.total, t.metode_bayar, t.tanggal, t.notes
                 FROM transactions t
                 JOIN business_units u ON u.id = t.unit_id
                 WHERE t.id = $1",
            )
            .bind(tid)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();

        trx_row.map(|(nama_unit, total, metode, tanggal, notes)| TransaksiModel {
            id: tid as i64,
            owner_id: owner_id as i64,
            unit_id: unit_id as i64,
            nama_unit,
            tanggal: tanggal.format("%Y-%m-%d %H:%M").to_string(),
            jenis: JenisTransaksi::Pemasukan,
            kategori: "Penjualan POS".to_string(),
            jumlah: total.to_f64().unwrap_or(0.0),
            keterangan: notes
                .unwrap_or_else(|| format!("Order POS #{} - {}", tid, metode)),
            metode_pembayaran: Some(metode),
            items: None,
        })
    } else {
        None
    };

    Ok(Some(QrisPaymentResponse {
        payment_code: code,
        unit_id: unit_id as i64,
        base_amount: base_amount.to_f64().unwrap_or(0.0),
        unique_code,
        total_amount: total_amount.to_f64().unwrap_or(0.0),
        qris_payload,
        status,
        auto_verify_enabled: auto_verify,
        mock_mode: state.gobiz_mock_mode,
        gobiz_tx_id,
        confirmed_by,
        expires_at: expires_at_utc,
        remaining_seconds,
        paid_at: paid_at.map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()),
        trx_id: trx_id_opt.map(|id| id as i64),
        transaksi,
    }))
}

pub async fn create_qris_payment(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreateQrisPaymentRequest>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return resp.into_response();
    }
    if let Err(err) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return err;
    }
    if let Err((status, msg)) = ensure_pos_ready_for_checkout(&state, &claims, payload.unit_id).await {
        return (
            status,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: msg,
                data: None,
            }),
        )
            .into_response();
    }

    // 1. Pastikan konfigurasi QRIS statis untuk unit usaha ini sudah diatur
    let cfg_row: Option<(Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT qris_static_string, gobiz_merchant_id, auth_status
         FROM unit_gobiz_configs
         WHERE unit_id = $1 AND owner_id = $2",
    )
    .bind(payload.unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let (static_qris, merchant_id_opt) = match cfg_row {
        Some((Some(qris), merchant_id, _)) if !qris.trim().is_empty() => (qris, merchant_id),
        _ => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: "QRIS statis untuk unit usaha ini belum dikonfigurasi. Minta Owner mengaturnya di menu Unit Usaha → Atur QRIS GoBiz.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // 2. Lepas reservasi sesi QRIS yang sudah kedaluwarsa terlebih dahulu agar stok bebas akurat
    expire_stale_qris_payments(&state, Some(payload.unit_id as i32), None).await;

    // 3. Validasi keranjang, harga resmi dari DB, diskon, dan kecukupan stok
    let prepared = match prepare_checkout_items(
        &state,
        claims.owner_id,
        payload.unit_id,
        &claims.role,
        &payload.items,
        payload.diskon_nominal,
        true,
    )
    .await
    {
        Ok(p) => p,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let base_amount = prepared.total_cek;
    let base_rupiah = base_amount.round_dp(0).to_i64().unwrap_or(0);
    if base_rupiah <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Nominal transaksi QRIS minimal Rp 1.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let expiry_secs = payload
        .expiry_seconds
        .unwrap_or(DEFAULT_EXPIRY_SECS)
        .clamp(MIN_EXPIRY_SECS, MAX_EXPIRY_SECS);

    let snapshot = CartSnapshot {
        items: prepared.items_json,
        diskon_nominal: prepared.diskon_dec.to_string(),
        customer_name: payload.customer_name.clone(),
        notes: payload.notes.clone(),
        keterangan: payload.keterangan.clone(),
        operation_mode: payload
            .operation_mode
            .clone()
            .unwrap_or_else(|| "fleksibel".to_string()),
    };
    let snapshot_json = serde_json::to_value(&snapshot).unwrap_or_default();

    let use_unique_code = payload.use_unique_code.unwrap_or(true);

    // 4. Alokasi kode unik (1..=99 jika use_unique_code=true, atau 0 untuk mode Tagih via QRIS nominal persis)
    // (cek lintas unit juga jika memakai gobiz_merchant_id yang sama agar tidak pernah bentrok!)
    let mut attempt = 0;
    let created_code = loop {
        attempt += 1;

        let used_totals: Vec<Decimal> = if let Some(ref mid) = merchant_id_opt {
            sqlx::query_scalar(
                "SELECT q.total_amount
                 FROM qris_payments q
                 LEFT JOIN unit_gobiz_configs c
                   ON c.unit_id = q.unit_id AND c.owner_id = q.owner_id
                 WHERE q.owner_id = $3
                   AND q.status = 'pending'
                   AND q.expires_at > now()
                   AND (q.unit_id = $1 OR c.gobiz_merchant_id = $2)",
            )
            .bind(payload.unit_id as i32)
            .bind(mid)
            .bind(claims.owner_id as i32)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default()
        } else {
            sqlx::query_scalar(
                "SELECT total_amount
                 FROM qris_payments
                 WHERE owner_id = $2 AND unit_id = $1 AND status = 'pending' AND expires_at > now()",
            )
            .bind(payload.unit_id as i32)
            .bind(claims.owner_id as i32)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default()
        };

        let used_set: HashSet<i64> = used_totals
            .into_iter()
            .filter_map(|d| d.round_dp(0).to_i64())
            .collect();

        let chosen_code = if use_unique_code {
            let mut candidates: Vec<i32> = (1..=99).collect();
            candidates.shuffle(&mut rand::thread_rng());
            candidates
                .into_iter()
                .find(|&code| !used_set.contains(&(base_rupiah + code as i64)))
        } else if !used_set.contains(&base_rupiah) {
            Some(0)
        } else {
            None
        };

        let Some(unique_code) = chosen_code else {
            let conflict_msg = if use_unique_code {
                "Terlalu banyak tagihan QRIS aktif dengan nominal sama. Tunggu beberapa saat atau batalkan tagihan lama.".to_string()
            } else {
                format!(
                    "Sudah ada tagihan QRIS aktif dengan nominal persis Rp {}. Selesaikan/batalkan tagihan sebelumnya atau aktifkan Kode Unik (+Rp 1–99).",
                    base_rupiah
                )
            };
            return (
                StatusCode::CONFLICT,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: conflict_msg,
                    data: None,
                }),
            )
                .into_response();
        };

        let total_rupiah = base_rupiah + unique_code as i64;
        let total_decimal = Decimal::from(total_rupiah);
        let dynamic_qris = match qris_emv::build_dynamic_qris(&static_qris, total_rupiah) {
            Ok(q) => q,
            Err(msg) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<QrisPaymentResponse> {
                        status: "error".to_string(),
                        message: msg,
                        data: None,
                    }),
                )
                    .into_response();
            }
        };

        let payment_code = generate_payment_code();
        let mut tx = match state.db.begin().await {
            Ok(tx) => tx,
            Err(e) => {
                state.metrics.inc_db_error();
                tracing::error!("Gagal memulai transaksi QRIS unit #{}: {}", payload.unit_id, e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<QrisPaymentResponse> {
                        status: "error".to_string(),
                        message: "Gagal membuat sesi pembayaran QRIS.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        };

        // Reservasi stok sementara dalam urutan product_id ascending (anti deadlock & anti post-payment stockout)
        let has_stock_hold = !prepared.stock_requirements.is_empty();
        for (&prod_id, &req_qty) in &prepared.stock_requirements {
            let hold_res = sqlx::query(
                "UPDATE inventories
                 SET reserved_qty = reserved_qty + $1
                 WHERE unit_id = $2 AND product_id = $3 AND (qty - reserved_qty) >= $1",
            )
            .bind(req_qty)
            .bind(payload.unit_id as i32)
            .bind(prod_id as i32)
            .execute(&mut *tx)
            .await;

            match hold_res {
                Ok(r) if r.rows_affected() == 1 => {}
                Ok(_) => {
                    let _ = tx.rollback().await;
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(ApiResponse::<QrisPaymentResponse> {
                            status: "error".to_string(),
                            message: format!(
                                "Gagal: Stok bebas untuk produk ID #{} tidak mencukupi untuk tagihan QRIS.",
                                prod_id
                            ),
                            data: None,
                        }),
                    )
                        .into_response();
                }
                Err(e) => {
                    let _ = tx.rollback().await;
                    state.metrics.inc_db_error();
                    tracing::error!(
                        "Gagal mereservasi stok produk #{} untuk QRIS unit #{}: {}",
                        prod_id,
                        payload.unit_id,
                        e
                    );
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ApiResponse::<QrisPaymentResponse> {
                            status: "error".to_string(),
                            message: "Gagal mereservasi stok untuk sesi pembayaran QRIS.".to_string(),
                            data: None,
                        }),
                    )
                        .into_response();
                }
            }
        }

        let insert_res = sqlx::query(
            "INSERT INTO qris_payments
                (payment_code, owner_id, unit_id, kasir_id, base_amount, unique_code, total_amount,
                 qris_payload, cart_snapshot, status, gobiz_merchant_id, stock_reserved, expires_at, created_at)
             VALUES
                ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'pending', $11, $12, now() + make_interval(secs => $10), now())",
        )
        .bind(&payment_code)
        .bind(claims.owner_id as i32)
        .bind(payload.unit_id as i32)
        .bind(claims.user_id as i32)
        .bind(base_amount)
        .bind(unique_code)
        .bind(total_decimal)
        .bind(&dynamic_qris)
        .bind(&snapshot_json)
        .bind(expiry_secs as f64)
        .bind(merchant_id_opt.as_deref())
        .bind(has_stock_hold)
        .execute(&mut *tx)
        .await;

        match insert_res {
            Ok(_) => {
                if let Err(e) = tx.commit().await {
                    state.metrics.inc_db_error();
                    tracing::error!("Gagal commit sesi QRIS unit #{}: {}", payload.unit_id, e);
                    return (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(ApiResponse::<QrisPaymentResponse> {
                            status: "error".to_string(),
                            message: "Gagal menyimpan sesi pembayaran QRIS.".to_string(),
                            data: None,
                        }),
                    )
                        .into_response();
                }
                break payment_code;
            }
            Err(sqlx::Error::Database(ref db_err)) if db_err.code().as_deref() == Some("23505") => {
                let _ = tx.rollback().await;
                if use_unique_code && attempt < 4 {
                    continue;
                }
                let conflict_msg = if use_unique_code {
                    "Terjadi bentrokan kode unik QRIS secara bersamaan. Silakan coba buat tagihan ulang."
                        .to_string()
                } else {
                    format!(
                        "Sudah ada tagihan QRIS aktif dengan nominal persis Rp {}. Selesaikan/batalkan tagihan sebelumnya atau aktifkan Kode Unik (+Rp 1–99).",
                        base_rupiah
                    )
                };
                return (
                    StatusCode::CONFLICT,
                    Json(ApiResponse::<QrisPaymentResponse> {
                        status: "error".to_string(),
                        message: conflict_msg,
                        data: None,
                    }),
                )
                    .into_response();
            }
            Err(e) => {
                let _ = tx.rollback().await;
                state.metrics.inc_db_error();
                tracing::error!("Gagal membuat sesi pembayaran QRIS unit #{}: {}", payload.unit_id, e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<QrisPaymentResponse> {
                        status: "error".to_string(),
                        message: "Gagal membuat sesi pembayaran QRIS.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
    };

    // Bangunkan background watcher GoBiz
    state.qris_watcher_notify.notify_one();

    match build_qris_payment_response(&state, &created_code).await {
        Ok(Some(resp)) => (
            StatusCode::CREATED,
            Json(ApiResponse {
                status: "success".to_string(),
                message: "QRIS dinamis berhasil dibuat. Silakan scan untuk menyelesaikan pembayaran.".to_string(),
                data: Some(resp),
            }),
        )
            .into_response(),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Sesi QRIS dibuat tetapi gagal dimuat kembali.".to_string(),
                data: None,
            }),
        )
            .into_response(),
    }
}

#[allow(clippy::result_large_err)]
async fn verify_payment_access(
    state: &AppState,
    claims: &Claims,
    payment_code: &str,
) -> Result<i64, axum::response::Response> {
    let row: Option<(i32, i32)> = sqlx::query_as(
        "SELECT owner_id, unit_id FROM qris_payments WHERE payment_code = $1",
    )
    .bind(payment_code)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let Some((owner_id, unit_id)) = row else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Sesi pembayaran QRIS tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response());
    };

    if owner_id as i64 != claims.owner_id {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Sesi pembayaran QRIS bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response());
    }

    ensure_unit_access(state, claims, unit_id as i64).await?;

    Ok(unit_id as i64)
}

pub async fn get_qris_payment_status(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(payment_code): Path<String>,
) -> impl IntoResponse {
    if let Err(err) = verify_payment_access(&state, &claims, &payment_code).await {
        return err;
    }

    // Auto-expire jika waktu pembayaran sudah habis (sekaligus melepas reservasi stok)
    expire_stale_qris_payments(&state, None, Some(&payment_code)).await;

    match build_qris_payment_response(&state, &payment_code).await {
        Ok(Some(resp)) => (
            StatusCode::OK,
            Json(ApiResponse {
                status: "success".to_string(),
                message: format!("Status pembayaran QRIS: {}", resp.status),
                data: Some(resp),
            }),
        )
            .into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Sesi pembayaran QRIS tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response(),
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memeriksa status QRIS {}: {}", payment_code, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: "Gagal memeriksa status pembayaran QRIS.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

pub async fn cancel_qris_payment(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(payment_code): Path<String>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return resp.into_response();
    }
    if let Err(err) = verify_payment_access(&state, &claims, &payment_code).await {
        return err;
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi batal QRIS {}: {}", payment_code, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: "Gagal membatalkan tagihan QRIS.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let row: Option<(i64, i32, serde_json::Value, String, bool, bool)> = match sqlx::query_as(
        "SELECT id, unit_id, cart_snapshot, status, stock_reserved, (expires_at <= now()) AS is_expired
         FROM qris_payments
         WHERE payment_code = $1
         FOR UPDATE",
    )
    .bind(&payment_code)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengunci QRIS {} saat pembatalan: {}", payment_code, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: "Gagal membatalkan tagihan QRIS.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let Some((qris_id, unit_id, snapshot_val, status, stock_reserved, is_expired)) = row else {
        let _ = tx.rollback().await;
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Sesi pembayaran QRIS tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if status == "pending" && is_expired {
        let _ = sqlx::query("UPDATE qris_payments SET status = 'expired' WHERE id = $1")
            .bind(qris_id)
            .execute(&mut *tx)
            .await;
        if stock_reserved {
            let _ = release_qris_reservation_in_tx(&mut tx, qris_id, unit_id, &snapshot_val).await;
        }
        let _ = tx.commit().await;
        let current = build_qris_payment_response(&state, &payment_code)
            .await
            .ok()
            .flatten();
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse {
                status: "error".to_string(),
                message: "Tagihan QRIS tidak dapat dibatalkan karena sudah kedaluwarsa.".to_string(),
                data: current,
            }),
        )
            .into_response();
    }

    if status != "pending" {
        let _ = tx.commit().await;
        let current = build_qris_payment_response(&state, &payment_code)
            .await
            .ok()
            .flatten();
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse {
                status: "error".to_string(),
                message: "Tagihan QRIS tidak dapat dibatalkan karena sudah selesai, kedaluwarsa, atau tidak lagi menunggu pembayaran.".to_string(),
                data: current,
            }),
        )
            .into_response();
    }

    if let Err(e) = sqlx::query("UPDATE qris_payments SET status = 'cancelled' WHERE id = $1")
        .bind(qris_id)
        .execute(&mut *tx)
        .await
    {
        let _ = tx.rollback().await;
        state.metrics.inc_db_error();
        tracing::error!("Gagal membatalkan QRIS {}: {}", payment_code, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Gagal membatalkan tagihan QRIS.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if stock_reserved {
        if let Err(e) = release_qris_reservation_in_tx(&mut tx, qris_id, unit_id, &snapshot_val).await {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal melepas reservasi stok QRIS {}: {}", payment_code, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<QrisPaymentResponse> {
                    status: "error".to_string(),
                    message: "Gagal membatalkan tagihan QRIS.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit pembatalan QRIS {}: {}", payment_code, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Gagal membatalkan tagihan QRIS.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let resp = build_qris_payment_response(&state, &payment_code)
        .await
        .ok()
        .flatten();
    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Tagihan QRIS berhasil dibatalkan.".to_string(),
            data: resp,
        }),
    )
        .into_response()
}

pub async fn confirm_qris_manual(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(payment_code): Path<String>,
) -> impl IntoResponse {
    if let Err(resp) = ensure_roles(&claims, &["owner", "manager"]) {
        return resp.into_response();
    }
    if let Err(err) = verify_payment_access(&state, &claims, &payment_code).await {
        return err;
    }

    match finalize_qris_payment(
        &state,
        &payment_code,
        None,
        "manual_override",
        Some((&claims.sub, &claims.role)),
    )
    .await
    {
        Ok(resp) => (
            StatusCode::OK,
            Json(ApiResponse {
                status: "success".to_string(),
                message: "Pembayaran QRIS berhasil dikonfirmasi secara manual dan transaksi dicatat.".to_string(),
                data: Some(resp),
            }),
        )
            .into_response(),
        Err((status, msg)) => (
            status,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: msg,
                data: None,
            }),
        )
            .into_response(),
    }
}

pub async fn mock_pay_qris(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(payment_code): Path<String>,
) -> impl IntoResponse {
    if !state.gobiz_mock_mode || state.is_production {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: "Endpoint simulasi QRIS hanya aktif saat GOBIZ_MOCK_MODE=true di non-production.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if let Err(resp) = ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return resp.into_response();
    }
    if let Err(err) = verify_payment_access(&state, &claims, &payment_code).await {
        return err;
    }

    let mock_tx_id = format!("MOCK-{}", payment_code);
    match finalize_qris_payment(&state, &payment_code, Some(mock_tx_id), "mock_auto", None).await {
        Ok(resp) => (
            StatusCode::OK,
            Json(ApiResponse {
                status: "success".to_string(),
                message: "[MOCK MODE] Simulasi pembayaran QRIS masuk berhasil dicatat.".to_string(),
                data: Some(resp),
            }),
        )
            .into_response(),
        Err((status, msg)) => (
            status,
            Json(ApiResponse::<QrisPaymentResponse> {
                status: "error".to_string(),
                message: msg,
                data: None,
            }),
        )
            .into_response(),
    }
}

// ==================== 3. FINALISASI ATOMIK PEMBAYARAN QRIS ====================

pub(crate) async fn finalize_qris_payment(
    state: &AppState,
    payment_code: &str,
    gobiz_tx_id: Option<String>,
    confirmed_by: &str,
    manual_actor: Option<(&str, &str)>,
) -> Result<QrisPaymentResponse, (StatusCode, String)> {
    let mut tx = state.db.begin().await.map_err(|e| {
        state.metrics.inc_db_error();
        tracing::error!("Gagal memulai transaksi finalisasi QRIS {}: {}", payment_code, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal memulai transaksi pembayaran QRIS.".to_string(),
        )
    })?;

    // Kunci baris sesi QRIS secara eksklusif (mencegah double checkout / race condition)
    let row: Option<(
        i64,
        i32,
        i32,
        i32,
        Decimal,
        i32,
        Decimal,
        serde_json::Value,
        String,
        Option<i32>,
        bool,
        bool,
    )> = sqlx::query_as(
        "SELECT id, owner_id, unit_id, kasir_id, base_amount, unique_code, total_amount,
                cart_snapshot, status, trx_id, (expires_at <= now()) AS is_expired, stock_reserved
         FROM qris_payments
         WHERE payment_code = $1
         FOR UPDATE",
    )
    .bind(payment_code)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        state.metrics.inc_db_error();
        tracing::error!("Gagal mengunci sesi QRIS {}: {}", payment_code, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal memproses sesi pembayaran QRIS.".to_string(),
        )
    })?;

    let Some((
        qris_id,
        owner_id,
        unit_id,
        kasir_id,
        _base_amount,
        unique_code,
        total_amount,
        snapshot_val,
        status,
        _existing_trx_id,
        is_expired,
        stock_reserved,
    )) = row
    else {
        return Err((
            StatusCode::NOT_FOUND,
            "Sesi pembayaran QRIS tidak ditemukan.".to_string(),
        ));
    };

    // Idempoten: jika sudah lunas sebelumnya, langsung kembalikan status terkini
    if status == "paid" {
        let _ = tx.commit().await;
        return build_qris_payment_response(state, payment_code)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Gagal memuat sesi QRIS yang sudah lunas.".to_string(),
                )
            });
    }

    if status != "pending" {
        return Err((
            StatusCode::CONFLICT,
            format!(
                "Sesi QRIS berstatus '{}' sehingga tidak dapat diselesaikan lagi.",
                status
            ),
        ));
    }

    if is_expired {
        let _ = sqlx::query("UPDATE qris_payments SET status = 'expired' WHERE id = $1")
            .bind(qris_id)
            .execute(&mut *tx)
            .await;
        if stock_reserved {
            let _ = release_qris_reservation_in_tx(&mut tx, qris_id, unit_id, &snapshot_val).await;
        }
        let _ = tx.commit().await;
        return Err((
            StatusCode::CONFLICT,
            "Sesi pembayaran QRIS telah kedaluwarsa.".to_string(),
        ));
    }

    // Pastikan gobiz_tx_id belum pernah digunakan oleh transaksi QRIS lain
    if let Some(ref gtx) = gobiz_tx_id {
        let already_claimed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM qris_payments WHERE gobiz_tx_id = $1 AND id <> $2)",
        )
        .bind(gtx)
        .bind(qris_id)
        .fetch_one(&mut *tx)
        .await
        .unwrap_or(false);

        if already_claimed {
            return Err((
                StatusCode::CONFLICT,
                "ID mutasi GoBiz ini sudah pernah dipakai untuk transaksi lain.".to_string(),
            ));
        }
    }

    let snapshot: CartSnapshot = serde_json::from_value(snapshot_val.clone()).map_err(|e| {
        tracing::error!("Snapshot keranjang QRIS {} tidak valid: {}", payment_code, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Snapshot keranjang QRIS tidak valid.".to_string(),
        )
    })?;

    // Lepaskan reservasi stok QRIS di dalam transaksi atomik yang sama tepat sebelum sp_proses_checkout_kasir
    // sehingga stok yang di-hold langsung dikonsumsi oleh transaksi ini tanpa celah race condition.
    if stock_reserved {
        release_qris_reservation_in_tx(&mut tx, qris_id, unit_id, &snapshot_val)
            .await
            .map_err(|e| {
                state.metrics.inc_db_error();
                tracing::error!(
                    "Gagal melepas reservasi stok saat finalisasi QRIS {}: {}",
                    payment_code,
                    e
                );
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Gagal memproses reservasi stok QRIS.".to_string(),
                )
            })?;
    }

    let diskon_dec = snapshot
        .diskon_nominal
        .parse::<Decimal>()
        .unwrap_or(Decimal::ZERO);

    let ref_label = gobiz_tx_id
        .as_deref()
        .map(|s| format!(" | Ref GoBiz: {}", s))
        .unwrap_or_default();
    let qris_meta = format!(
        "[QRIS {} | Kode Unik: +Rp {} | Total Bayar: Rp {}{}]",
        payment_code,
        unique_code,
        total_amount.round_dp(0),
        ref_label
    );
    let base_notes = snapshot
        .notes
        .or(snapshot.keterangan)
        .unwrap_or_default();
    let final_notes = if base_notes.trim().is_empty() {
        qris_meta
    } else {
        format!("{} {}", base_notes.trim(), qris_meta)
    };

    // Panggil Stored Procedure checkout kasir secara atomik di dalam transaksi yang sama
    let sp_res: (
        Option<i32>,
        Option<Decimal>,
        Option<String>,
        Option<String>,
    ) = sqlx::query_as(
        "CALL sp_proses_checkout_kasir($1, $2, $3, $4, $5, $6, $7, $8, NULL, NULL, NULL, NULL)",
    )
    .bind(unit_id)
    .bind(kasir_id)
    .bind("QRIS")
    .bind(&snapshot.items)
    .bind(&snapshot.customer_name)
    .bind(Some(final_notes))
    .bind(&snapshot.operation_mode)
    .bind(diskon_dec)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        state.metrics.inc_db_error();
        tracing::error!("Gagal memproses checkout QRIS {} di DB: {}", payment_code, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal memproses checkout QRIS di database.".to_string(),
        )
    })?;

    let sp_status = sp_res.2.unwrap_or_else(|| "error".to_string());
    let sp_msg = sp_res
        .3
        .unwrap_or_else(|| "Gagal menyelesaikan checkout kasir.".to_string());
    if sp_status == "error" {
        // Jika pembayaran GoBiz otomatis sudah masuk tetapi stok habis, tandai sesi sebagai 'failed'
        // dan catat audit log agar tidak loop di watcher dan mudah direkonsiliasi.
        if confirmed_by == "gobiz_auto" {
            let _ = sqlx::query(
                "UPDATE qris_payments
                 SET status = 'failed',
                     gobiz_tx_id = COALESCE($2, gobiz_tx_id),
                     confirmed_by = $3
                 WHERE id = $1",
            )
            .bind(qris_id)
            .bind(&gobiz_tx_id)
            .bind(confirmed_by)
            .execute(&mut *tx)
            .await;
            let _ = sqlx::query(
                "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
                 VALUES ($1, 'gobiz_watcher', 'system', 'QRIS_POST_PAYMENT_FAILED', 'POS', $2, $3, now())",
            )
            .bind(owner_id)
            .bind(format!("QRIS {}", payment_code))
            .bind(format!(
                "Dana Rp {} masuk (GoBiz {:?}) namun checkout gagal: {}",
                total_amount.round_dp(0),
                gobiz_tx_id,
                sp_msg
            ))
            .execute(&mut *tx)
            .await;
            let _ = tx.commit().await;
            return Err((StatusCode::CONFLICT, sp_msg));
        }
        return Err((StatusCode::BAD_REQUEST, sp_msg));
    }

    let trx_id = sp_res.0.ok_or_else(|| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Stored procedure checkout tidak mengembalikan ID transaksi.".to_string(),
        )
    })?;

    sqlx::query(
        "UPDATE qris_payments
         SET status = 'paid',
             gobiz_tx_id = COALESCE($2, gobiz_tx_id),
             trx_id = $3,
             confirmed_by = $4,
             paid_at = now()
         WHERE id = $1",
    )
    .bind(qris_id)
    .bind(&gobiz_tx_id)
    .bind(trx_id)
    .bind(confirmed_by)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        state.metrics.inc_db_error();
        tracing::error!("Gagal memperbarui status pembayaran QRIS {}: {}", payment_code, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal memperbarui status pembayaran QRIS.".to_string(),
        )
    })?;

    if let Some((aktor, role)) = manual_actor {
        let _ = sqlx::query(
            "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
             VALUES ($1, $2, $3, 'Konfirmasi Manual QRIS', 'POS QRIS', $4, $5, now())",
        )
        .bind(owner_id)
        .bind(aktor)
        .bind(role)
        .bind(format!("Unit #{}", unit_id))
        .bind(format!(
            "Konfirmasi manual QRIS {} -> Transaksi #{} (Total bayar Rp {}, kode unik +Rp {}).",
            payment_code,
            trx_id,
            total_amount.round_dp(0),
            unique_code
        ))
        .execute(&mut *tx)
        .await;
    }

    tx.commit().await.map_err(|e| {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit transaksi pembayaran QRIS {}: {}", payment_code, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal menyimpan transaksi pembayaran QRIS.".to_string(),
        )
    })?;

    tracing::info!(
        "Pembayaran QRIS {} lunas ({}) -> Transaksi #{} di unit #{} ({})",
        payment_code,
        confirmed_by,
        trx_id,
        unit_id,
        Local::now().format("%H:%M:%S")
    );

    build_qris_payment_response(state, payment_code)
        .await
        .ok()
        .flatten()
        .ok_or_else(|| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Pembayaran tercatat tetapi gagal memuat respons terbaru.".to_string(),
            )
        })
}

// ==================== 4. BACKGROUND WATCHER GOBIZ (HEMAT REQUEST) ====================

#[derive(Debug)]
struct ActivePendingSession {
    payment_code: String,
    unit_id: i32,
    unique_code: i32,
    total_amount: Decimal,
    age_seconds: i64,
    access_token_enc: String,
    refresh_token_enc: Option<String>,
    poll_interval_secs: i32,
}

/// Menjalankan satu background task singleton di dalam Rust backend-core yang hanya
/// mem-poll API GoBiz ketika ada minimal 1 sesi QRIS `pending` aktif pada unit yang `connected`.
pub fn spawn_qris_watcher(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut last_poll_by_merchant: HashMap<(i32, String), Instant> = HashMap::new();
        tracing::info!("QRIS GoBiz background watcher siap (idle sampai ada tagihan pending).");

        loop {
            // 1. Auto-expire seluruh sesi yang sudah lewat batas waktu sekaligus melepas reservasi stok
            expire_stale_qris_payments(&state, None, None).await;

            // 2. Ambil semua sesi pending yang unit-nya sudah terhubung ke GoBiz (terisolasi per owner_id)
            let rows: Vec<(
                String,
                i32,
                i32,
                Decimal,
                i64,
                String,
                String,
                Option<String>,
                i32,
                i32,
            )> = match sqlx::query_as(
                "SELECT q.payment_code, q.unit_id, q.unique_code, q.total_amount,
                        EXTRACT(EPOCH FROM (now() - q.created_at))::BIGINT AS age_seconds,
                        c.gobiz_merchant_id, c.access_token_enc, c.refresh_token_enc,
                        c.poll_interval_secs, q.owner_id
                 FROM qris_payments q
                 JOIN unit_gobiz_configs c
                   ON c.unit_id = q.unit_id AND c.owner_id = q.owner_id
                 WHERE q.status = 'pending'
                   AND q.expires_at > now()
                   AND c.auth_status = 'connected'
                   AND c.gobiz_merchant_id IS NOT NULL
                   AND c.access_token_enc IS NOT NULL
                 ORDER BY q.created_at ASC",
            )
            .fetch_all(&state.db)
            .await
            {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!("Watcher QRIS gagal query DB: {}", e);
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    continue;
                }
            };

            if rows.is_empty() || state.gobiz_mock_mode {
                // Bersihkan entri poll lama agar tidak menumpuk di memori saat idle
                last_poll_by_merchant.retain(|_, ts| ts.elapsed().as_secs() < 3600);
                // Tidak ada sesi pending aktif -> tidur total (0 request ke GoBiz)
                tokio::select! {
                    _ = state.qris_watcher_notify.notified() => {},
                    _ = tokio::time::sleep(std::time::Duration::from_secs(60)) => {},
                }
                continue;
            }

            // Kelompokkan per (owner_id, merchant_id) untuk isolasi penuh lintas-tenant
            let mut by_merchant: HashMap<(i32, String), Vec<ActivePendingSession>> = HashMap::new();
            for r in rows {
                by_merchant
                    .entry((r.9, r.5.clone()))
                    .or_default()
                    .push(ActivePendingSession {
                        payment_code: r.0,
                        unit_id: r.1,
                        unique_code: r.2,
                        total_amount: r.3,
                        age_seconds: r.4.max(0),
                        access_token_enc: r.6,
                        refresh_token_enc: r.7,
                        poll_interval_secs: r.8.max(5),
                    });
            }

            // Jalankan polling tiap grup (owner_id, merchant_id) secara paralel (terbatas 4 konkurensi)
            // agar merchant yang lambat tidak memblokir tenant lain (anti head-of-line blocking).
            let sem = Arc::new(tokio::sync::Semaphore::new(4));
            let mut join_set: tokio::task::JoinSet<()> = tokio::task::JoinSet::new();

            for ((owner_id, merchant_id), sessions) in by_merchant {
                let min_interval_secs = sessions
                    .iter()
                    .map(|s| s.poll_interval_secs)
                    .min()
                    .unwrap_or(6)
                    .max(5) as u64;

                let poll_key = (owner_id, merchant_id.clone());
                if let Some(last) = last_poll_by_merchant.get(&poll_key) {
                    if last.elapsed().as_secs() < min_interval_secs {
                        continue;
                    }
                }
                last_poll_by_merchant.insert(poll_key, Instant::now());

                let state_cloned = state.clone();
                let sem_cloned = sem.clone();
                join_set.spawn(async move {
                    let Ok(_permit) = sem_cloned.acquire_owned().await else {
                        return;
                    };
                    poll_single_merchant_sessions(state_cloned, owner_id, merchant_id, sessions)
                        .await;
                });
            }

            while join_set.join_next().await.is_some() {}

            // Jeda singkat sebelum memeriksa merchant berikutnya yang jatuh tempo
            tokio::select! {
                _ = state.qris_watcher_notify.notified() => {},
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {},
            }
        }
    });
}

async fn poll_single_merchant_sessions(
    state: Arc<AppState>,
    owner_id: i32,
    merchant_id: String,
    sessions: Vec<ActivePendingSession>,
) {
    let Some(first) = sessions.first() else {
        return;
    };

    let mut access_token = match qris_emv::decrypt_secret(
        &first.access_token_enc,
        &state.gobiz_encryption_key,
    ) {
        Ok(t) => t,
        Err(e) => {
            tracing::error!(
                "Gagal mendekripsi token GoBiz owner #{} merchant {}: {}",
                owner_id,
                merchant_id,
                e
            );
            return;
        }
    };

    let mut fetch_res =
        gobiz::fetch_recent_transactions(&state.http, &access_token, &merchant_id, 1, 30).await;

    // Jika 401 Unauthorized, coba refresh token sekali sebelum menandai 'expired'
    if let Err(GoBizError::Unauthorized(_)) = fetch_res {
        let refreshed = if let Some(ref r_enc) = first.refresh_token_enc {
            if let Ok(rt) = qris_emv::decrypt_secret(r_enc, &state.gobiz_encryption_key) {
                gobiz::refresh_access_token(&rt, state.gobiz_mock_mode)
                    .await
                    .ok()
            } else {
                None
            }
        } else {
            None
        };

        if let Some(new_tokens) = refreshed {
            if let Ok(new_acc_enc) =
                qris_emv::encrypt_secret(&new_tokens.access_token, &state.gobiz_encryption_key)
            {
                let new_ref_enc = new_tokens.refresh_token.as_deref().and_then(|rt| {
                    qris_emv::encrypt_secret(rt, &state.gobiz_encryption_key).ok()
                });
                let _ = sqlx::query(
                    "UPDATE unit_gobiz_configs
                     SET access_token_enc = $1,
                         refresh_token_enc = COALESCE($2, refresh_token_enc),
                         last_error = NULL,
                         updated_at = now()
                     WHERE owner_id = $3 AND gobiz_merchant_id = $4",
                )
                .bind(&new_acc_enc)
                .bind(&new_ref_enc)
                .bind(owner_id)
                .bind(&merchant_id)
                .execute(&state.db)
                .await;
                access_token = new_tokens.access_token;
                fetch_res = gobiz::fetch_recent_transactions(
                    &state.http,
                    &access_token,
                    &merchant_id,
                    1,
                    30,
                )
                .await;
            }
        }
    }

    match fetch_res {
        Ok(transactions) => {
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs
                 SET last_polled_at = now(), last_error = NULL
                 WHERE owner_id = $1 AND gobiz_merchant_id = $2",
            )
            .bind(owner_id)
            .bind(&merchant_id)
            .execute(&state.db)
            .await;

            let now_utc = Utc::now();
            let mut consumed_codes: HashSet<String> = HashSet::new();
            for gtx in transactions {
                if !matches!(gtx.status.as_str(), "SETTLEMENT" | "CAPTURE") {
                    continue;
                }
                // Wajib memiliki timestamp transaksi valid agar mutasi lama tanpa waktu tidak melunasi tagihan baru
                let Some(tx_time) = gtx.transaction_time else {
                    continue;
                };

                let claimed: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM qris_payments WHERE gobiz_tx_id = $1)",
                )
                .bind(&gtx.tx_id)
                .fetch_one(&state.db)
                .await
                .unwrap_or(true);
                if claimed {
                    continue;
                }

                let matched_session = sessions.iter().find(|s| {
                    if consumed_codes.contains(&s.payment_code) {
                        return false;
                    }
                    let amount_match =
                        s.total_amount.round_dp(0) == gtx.amount_rupiah.round_dp(0);
                    if !amount_match {
                        return false;
                    }
                    let created_utc = now_utc - Duration::seconds(s.age_seconds);
                    // Mode nominal pas (unique_code == 0) wajib tx_time >= created_utc (tidak mundur 30 detik)
                    let min_allowed = if s.unique_code == 0 {
                        created_utc
                    } else {
                        created_utc - Duration::seconds(15)
                    };
                    tx_time >= min_allowed
                });

                if let Some(sess) = matched_session {
                    tracing::info!(
                        "Watcher QRIS menemukan mutasi cocok: Rp {} (GoBiz {}) -> {} (Owner #{} Unit #{})",
                        gtx.amount_rupiah,
                        gtx.tx_id,
                        sess.payment_code,
                        owner_id,
                        sess.unit_id
                    );
                    match finalize_qris_payment(
                        &state,
                        &sess.payment_code,
                        Some(gtx.tx_id.clone()),
                        "gobiz_auto",
                        None,
                    )
                    .await
                    {
                        Ok(_) => {
                            consumed_codes.insert(sess.payment_code.clone());
                        }
                        Err((_, err_msg)) => {
                            tracing::warn!(
                                "Gagal finalisasi otomatis QRIS {}: {}",
                                sess.payment_code,
                                err_msg
                            );
                        }
                    }
                }
            }
        }
        Err(GoBizError::Unauthorized(msg)) => {
            tracing::warn!(
                "Token GoBiz owner #{} merchant {} kedaluwarsa ({}). Menghentikan polling hingga Owner login OTP ulang.",
                owner_id,
                merchant_id,
                msg
            );
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs
                 SET auth_status = 'expired',
                     last_error = $1,
                     updated_at = now()
                 WHERE owner_id = $2 AND gobiz_merchant_id = $3",
            )
            .bind("Sesi GoBiz kedaluwarsa. Owner perlu verifikasi OTP ulang di pengaturan QRIS.")
            .bind(owner_id)
            .bind(&merchant_id)
            .execute(&state.db)
            .await;
        }
        Err(err) => {
            let msg = err.to_string();
            tracing::warn!(
                "Error polling GoBiz owner #{} merchant {}: {}",
                owner_id,
                merchant_id,
                msg
            );
            let _ = sqlx::query(
                "UPDATE unit_gobiz_configs
                 SET last_error = $1, updated_at = now()
                 WHERE owner_id = $2 AND gobiz_merchant_id = $3",
            )
            .bind(&msg)
            .bind(owner_id)
            .bind(&merchant_id)
            .execute(&state.db)
            .await;
        }
    }
}
