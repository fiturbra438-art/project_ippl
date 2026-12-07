#![allow(clippy::redundant_pattern_matching, clippy::type_complexity)]

pub mod ai;
pub mod ai_gateway;
pub mod auth;
pub mod dashboard;
pub mod email;
pub mod gobiz;
pub mod gudang;
pub mod karyawan;
pub mod models;
pub mod observability;
pub mod pos;
pub mod produk;
pub mod qris;
pub mod qris_emv;
pub mod ratelimit;
pub mod schemas;
pub mod state;
pub mod usaha;

use axum::{
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderName, HeaderValue, StatusCode},
    middleware::Next,
    response::Response,
    routing::{delete, get, patch, post, put},
    Router,
};
use state::AppState;
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

pub const DEFAULT_MAX_BODY_BYTES: usize = 10 * 1024 * 1024; // 10 MiB

pub fn validate_startup_config(
    app_env: Option<&str>,
    cors_origin: Option<&str>,
    jwt_secret: Option<&str>,
) -> Result<(), String> {
    let secret = jwt_secret
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "JWT_SECRET wajib diatur dan tidak boleh kosong.".to_string())?;

    let is_prod = app_env
        .map(|e| e.trim().eq_ignore_ascii_case("production"))
        .unwrap_or(false);

    if is_prod {
        if secret.chars().count() < 32
            || secret == "ganti_dengan_random_secret_jwt_minimal_32_karakter"
            || secret == "generate_random_secret_minimal_32_characters"
        {
            return Err(
                "Startup ditolak (APP_ENV=production): JWT_SECRET terlalu lemah (wajib minimal 32 karakter acak dan bukan contoh template)."
                    .to_string(),
            );
        }

        let raw_cors = cors_origin.map(str::trim).unwrap_or("");
        if raw_cors.is_empty() {
            return Err(
                "Startup ditolak (APP_ENV=production): CORS_ORIGIN wajib diatur secara eksplisit dan tidak boleh kosong."
                    .to_string(),
            );
        }

        let origins: Vec<&str> = raw_cors
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if origins.is_empty() || origins.iter().any(|o| *o == "*" || o.contains('*')) {
            return Err(
                "Startup ditolak (APP_ENV=production): CORS_ORIGIN tidak boleh berisi wildcard ('*')."
                    .to_string(),
            );
        }
    }

    Ok(())
}

pub fn validate_gobiz_encryption_key(
    app_env: Option<&str>,
    jwt_secret: &str,
    gobiz_key: Option<&str>,
) -> Result<(), String> {
    let is_prod = app_env
        .map(|v| v.trim().eq_ignore_ascii_case("production"))
        .unwrap_or(false);
    if !is_prod {
        return Ok(());
    }
    let key = gobiz_key.map(str::trim).unwrap_or("");
    if key.chars().count() < 32 {
        return Err(
            "Startup ditolak (APP_ENV=production): GOBIZ_ENCRYPTION_KEY wajib minimal 32 karakter."
                .to_string(),
        );
    }
    if key == jwt_secret.trim() {
        return Err(
            "Startup ditolak (APP_ENV=production): GOBIZ_ENCRYPTION_KEY tidak boleh sama dengan JWT_SECRET."
                .to_string(),
        );
    }
    Ok(())
}

pub async fn security_headers_middleware(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let is_web_entrypoint = matches!(
        path.as_str(),
        "/" | "/index.html"
            | "/flutter_bootstrap.js"
            | "/flutter_service_worker.js"
            | "/main.dart.js"
            | "/version.json"
            | "/manifest.json"
    );

    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        HeaderName::from_static("x-content-type-options"),
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    headers.insert(
        HeaderName::from_static("referrer-policy"),
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.insert(
        HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static(
            "accelerometer=(), camera=(), geolocation=(), gyroscope=(), magnetometer=(), microphone=(), payment=(), usb=()",
        ),
    );
    if is_web_entrypoint {
        headers.insert(
            HeaderName::from_static("cache-control"),
            HeaderValue::from_static("no-cache, no-store, must-revalidate"),
        );
        headers.insert(
            HeaderName::from_static("pragma"),
            HeaderValue::from_static("no-cache"),
        );
    }
    if state.is_production {
        headers.insert(
            HeaderName::from_static("strict-transport-security"),
            HeaderValue::from_static("max-age=31536000; includeSubDomains; preload"),
        );
    }
    response
}

pub async fn readiness(State(state): State<Arc<AppState>>) -> (StatusCode, &'static str) {
    let query = "SELECT (
        1 = 1
        AND to_regclass('public.users') IS NOT NULL
        AND to_regclass('public.business_units') IS NOT NULL
        AND to_regclass('public.products') IS NOT NULL
        AND to_regclass('public.transactions') IS NOT NULL
        AND to_regclass('public.audit_logs') IS NOT NULL
    )";
    match sqlx::query_scalar::<_, bool>(query)
        .fetch_one(&state.db)
        .await
    {
        Ok(true) => (StatusCode::OK, "ready"),
        Ok(false) => (StatusCode::SERVICE_UNAVAILABLE, "not ready"),
        Err(_) => {
            state.metrics.inc_db_error();
            (StatusCode::SERVICE_UNAVAILABLE, "not ready")
        }
    }
}

pub fn build_app(
    shared_state: Arc<AppState>,
    cors_origin_env: &str,
    web_dir_override: Option<&str>,
) -> Router {
    let allowed_origins: Vec<axum::http::HeaderValue> = cors_origin_env
        .split(',')
        .filter_map(|s| s.trim().parse::<axum::http::HeaderValue>().ok())
        .collect();
    let cors = CorsLayer::new()
        .allow_origin(allowed_origins)
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::PUT,
            axum::http::Method::PATCH,
            axum::http::Method::DELETE,
            axum::http::Method::OPTIONS,
        ])
        .allow_headers([
            axum::http::header::AUTHORIZATION,
            axum::http::header::CONTENT_TYPE,
            axum::http::HeaderName::from_static("x-client-platform"),
            observability::X_REQUEST_ID,
        ])
        .expose_headers([observability::X_REQUEST_ID]);

    let default_web_dir = format!("{}/../../frontend/build/web", env!("CARGO_MANIFEST_DIR"));
    let web_dir = web_dir_override.unwrap_or(&default_web_dir);
    let index_file = format!("{}/index.html", web_dir);
    let serve_dir = ServeDir::new(web_dir).fallback(ServeFile::new(&index_file));

    let max_body_bytes = std::env::var("MAX_REQUEST_BODY_BYTES")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&n| n >= 1024)
        .unwrap_or(DEFAULT_MAX_BODY_BYTES);

    Router::new()
        .route("/health", get(|| async { "Rust Core Backend OK" }))
        .route("/ready", get(readiness))
        .route("/metrics", get(observability::metrics_handler))
        // ==================== 1. MODUL AUTENTIKASI ====================
        .route("/api/auth/owner/register", post(auth::register_owner))
        .route("/api/auth/owner/login", post(auth::login_owner))
        .route("/api/auth/owner/resend-otp", post(auth::resend_owner_otp))
        .route("/api/auth/owner/verify-2fa", post(auth::verify_owner_2fa))
        .route(
            "/api/auth/owner/upgrade-tier",
            post(auth::upgrade_owner_tier),
        )
        .route("/api/auth/karyawan/login", post(auth::login_karyawan))
        .route("/api/auth/me", get(auth::me))
        // ==================== 2. MODUL UNIT USAHA ====================
        .route(
            "/api/usaha",
            get(usaha::list_usaha).post(usaha::create_usaha),
        )
        .route(
            "/api/usaha/:id",
            get(usaha::get_usaha_detail)
                .put(usaha::update_usaha)
                .delete(usaha::delete_usaha),
        )
        .route("/api/usaha/:id/toggle-pos", patch(usaha::toggle_pos))
        .route(
            "/api/usaha/:unit_id/qris-config",
            get(qris::get_unit_qris_config).put(qris::update_unit_qris_config),
        )
        .route(
            "/api/usaha/:unit_id/qris-config/upload-image",
            post(qris::upload_unit_qris_image),
        )
        .route(
            "/api/usaha/:unit_id/qris-config/request-otp",
            post(qris::request_gobiz_otp),
        )
        .route(
            "/api/usaha/:unit_id/qris-config/verify-otp",
            post(qris::verify_gobiz_otp),
        )
        .route(
            "/api/usaha/:unit_id/qris-config/login-email",
            post(qris::login_gobiz_email),
        )
        .route(
            "/api/usaha/:unit_id/qris-config/disconnect",
            delete(qris::disconnect_gobiz),
        )
        // ==================== 3. MODUL PRODUK & STOK ====================
        .route(
            "/api/produk",
            get(produk::list_produk).post(produk::create_produk),
        )
        .route("/api/produk/low-stock", get(produk::list_low_stock))
        .route("/api/produk/import", post(produk::import_produk))
        .route(
            "/api/produk/:id",
            get(produk::get_produk_detail)
                .put(produk::update_produk)
                .delete(produk::delete_produk),
        )
        .route("/api/produk/:id/stok", patch(produk::adjust_stok))
        // ==================== 4. MODUL POS & TRANSAKSI ====================
        .route("/api/pos/shift/:unit_id", get(pos::get_shift_status))
        .route("/api/pos/shift/buka", post(pos::buka_shift))
        .route("/api/pos/shift/tutup", post(pos::tutup_shift))
        .route("/api/pos/checkout", post(pos::checkout_pos))
        .route("/api/pos/qris/create", post(qris::create_qris_payment))
        .route(
            "/api/pos/qris/:payment_code/status",
            get(qris::get_qris_payment_status),
        )
        .route(
            "/api/pos/qris/:payment_code/cancel",
            post(qris::cancel_qris_payment),
        )
        .route(
            "/api/pos/qris/:payment_code/confirm-manual",
            post(qris::confirm_qris_manual),
        )
        .route(
            "/api/pos/qris/:payment_code/mock-pay",
            post(qris::mock_pay_qris),
        )
        .route("/api/pos/orders/active", get(pos::list_active_orders))
        .route("/api/pos/rental/return", post(pos::return_rental))
        .route("/api/pos/service/status", patch(pos::update_service_status))
        .route(
            "/api/transaksi",
            get(pos::list_transaksi).post(pos::create_transaksi_manual),
        )
        .route("/api/transaksi/:id", get(pos::get_transaksi_detail))
        .route("/api/transaksi/:id/refund", post(pos::refund_transaksi))
        // ==================== 5. MODUL GUDANG & PERMINTAAN STOK ====================
        .route(
            "/api/gudang/permintaan",
            get(gudang::list_permintaan_stok).post(gudang::create_permintaan_stok),
        )
        .route(
            "/api/gudang/permintaan/:id/status",
            patch(gudang::update_status_permintaan),
        )
        .route(
            "/api/gudang/opname",
            get(gudang::list_stok_opname).post(gudang::create_stok_opname),
        )
        .route(
            "/api/gudang/transfer",
            get(gudang::list_transfer_stok).post(gudang::create_transfer_stok),
        )
        .route(
            "/api/gudang/transfer/:id/status",
            patch(gudang::update_status_transfer),
        )
        .route("/api/gudang/units", get(gudang::list_transfer_units))
        .route(
            "/api/gudang/unit-products",
            get(gudang::list_unit_transfer_products),
        )
        .route("/api/gudang/mutasi", get(gudang::list_mutasi_stok))
        // ==================== 6. MODUL DASHBOARD & LAPORAN ====================
        .route(
            "/api/dashboard/summary",
            get(dashboard::get_dashboard_summary),
        )
        .route(
            "/api/laporan/keuangan",
            get(dashboard::get_laporan_keuangan),
        )
        // ==================== 7. MODUL MANAJEMEN KARYAWAN & AUDIT ====================
        .route(
            "/api/karyawan",
            get(karyawan::list_karyawan).post(karyawan::create_karyawan),
        )
        .route(
            "/api/karyawan/:id",
            put(karyawan::update_karyawan).delete(karyawan::delete_karyawan),
        )
        .route("/api/audit-logs", get(karyawan::list_audit_logs))
        // ==================== 8. MODUL AI & ANALYTICS ====================
        .route("/api/ai/chat", post(ai::chat_ai))
        .route("/ai/chat", post(ai::chat_ai))
        .route("/api/ai/conversations", get(ai::list_conversations))
        .route("/ai/conversations", get(ai::list_conversations))
        .route("/api/ai/conversations/:id/messages", get(ai::list_messages))
        .route("/ai/conversations/:id/messages", get(ai::list_messages))
        .route("/api/ai/forecast/:unit_id", get(ai::get_forecast))
        .route(
            "/api/ai/forecast/:unit_id/products",
            get(ai::get_product_forecast),
        )
        .route("/api/ai/anomali", get(ai::get_anomali))
        .route("/api/ai/anomali/resolve", post(ai::resolve_anomali))
        .route("/api/ai/reallocation", get(ai::get_reallocation))
        .route("/api/ai/portfolio", get(ai::get_portfolio))
        .route("/api/ai/what-if", post(ai::what_if))
        // Fallback Web UI Flutter
        .fallback_service(serve_dir)
        .layer(DefaultBodyLimit::max(max_body_bytes))
        .layer(axum::middleware::from_fn_with_state(
            shared_state.clone(),
            ai_gateway::forward_ai_request,
        ))
        .layer(cors)
        .layer(axum::middleware::from_fn_with_state(
            shared_state.clone(),
            security_headers_middleware,
        ))
        .layer(axum::middleware::from_fn_with_state(
            shared_state.clone(),
            observability::request_observability_middleware,
        ))
        .with_state(shared_state)
}

#[cfg(test)]
mod hardening_tests {
    use super::{validate_gobiz_encryption_key, validate_startup_config};

    #[test]
    fn rejects_weak_or_reused_gobiz_encryption_key_in_production() {
        let jwt = "super_strong_jwt_secret_key_for_prod_123456";
        assert!(validate_gobiz_encryption_key(Some("production"), jwt, None).is_err());
        assert!(validate_gobiz_encryption_key(Some("production"), jwt, Some("pendek")).is_err());
        assert!(validate_gobiz_encryption_key(Some("production"), jwt, Some(jwt)).is_err());
        assert!(validate_gobiz_encryption_key(
            Some("production"),
            jwt,
            Some("separate_gobiz_aes_key_minimum_32_characters_ok")
        )
        .is_ok());
        assert!(validate_gobiz_encryption_key(Some("development"), jwt, None).is_ok());
    }

    #[test]
    fn rejects_weak_jwt_or_wildcard_cors_in_production() {
        // JWT_SECRET < 32 karakter ditolak di production
        assert!(validate_startup_config(
            Some("production"),
            Some("https://app.usaha.id"),
            Some("terlalu_pendek_123"),
        )
        .is_err());

        // CORS_ORIGIN kosong atau tidak diset ditolak di production
        assert!(validate_startup_config(
            Some("production"),
            None,
            Some("kunci_rahasia_produksi_sangat_panjang_minimal_32_karakter"),
        )
        .is_err());
        assert!(validate_startup_config(
            Some("production"),
            Some("   "),
            Some("kunci_rahasia_produksi_sangat_panjang_minimal_32_karakter"),
        )
        .is_err());

        // CORS_ORIGIN berisi '*' ditolak di production
        assert!(validate_startup_config(
            Some("production"),
            Some("*"),
            Some("kunci_rahasia_produksi_sangat_panjang_minimal_32_karakter"),
        )
        .is_err());
        assert!(validate_startup_config(
            Some("production"),
            Some("https://app.usaha.id, *"),
            Some("kunci_rahasia_produksi_sangat_panjang_minimal_32_karakter"),
        )
        .is_err());

        // Konfigurasi production yang kuat dan eksplisit diizinkan
        assert!(validate_startup_config(
            Some("production"),
            Some("https://app.usaha.id,https://pos.usaha.id"),
            Some("kunci_rahasia_produksi_sangat_panjang_minimal_32_karakter"),
        )
        .is_ok());

        // Lingkungan development tetap fleksibel selama JWT_SECRET tersedia
        assert!(validate_startup_config(Some("development"), None, Some("dev_secret_key")).is_ok());
    }
}
