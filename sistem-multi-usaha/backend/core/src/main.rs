use core_backend::{build_app, state::AppState, validate_gobiz_encryption_key, validate_startup_config};
use std::sync::Arc;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

#[tokio::main]
async fn main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    // Load .env
    dotenvy::dotenv().ok();

    let app_env = std::env::var("APP_ENV").ok();
    let raw_cors_origin = std::env::var("CORS_ORIGIN").ok();
    let raw_jwt_secret = std::env::var("JWT_SECRET").ok();
    let raw_gobiz_key = std::env::var("GOBIZ_ENCRYPTION_KEY").ok();

    if let Err(err) = validate_startup_config(
        app_env.as_deref(),
        raw_cors_origin.as_deref(),
        raw_jwt_secret.as_deref(),
    ) {
        tracing::error!("{}", err);
        std::process::exit(1);
    }
    if let Err(err) = validate_gobiz_encryption_key(
        app_env.as_deref(),
        raw_jwt_secret.as_deref().unwrap_or(""),
        raw_gobiz_key.as_deref(),
    ) {
        tracing::error!("{}", err);
        std::process::exit(1);
    }

    let database_url = std::env::var("DATABASE_URL")
        .expect("DATABASE_URL wajib diatur; backend tidak boleh memakai kredensial default");

    tracing::info!("Menghubungkan ke PostgreSQL");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(10)
        .connect(&database_url)
        .await
        .expect("Gagal terhubung ke database PostgreSQL!");

    let shared_state = Arc::new(AppState::new(pool).await);
    core_backend::qris::spawn_qris_watcher(shared_state.clone());

    let cors_origin_env = raw_cors_origin.unwrap_or_else(|| {
        "http://localhost:8000,http://127.0.0.1:8000,http://localhost:3000".to_string()
    });
    let web_dir = std::env::var("WEB_DIR").ok();

    // DefaultBodyLimit (dibaca dari MAX_REQUEST_BODY_BYTES) dan security_headers_middleware
    // sudah dipasang terpusat di build_app() agar tidak terjadi duplikasi/override layer.
    let app = build_app(shared_state, &cors_origin_env, web_dir.as_deref());

    let listener = tokio::net::TcpListener::bind("0.0.0.0:8000")
        .await
        .expect("Failed to bind port 8000");

    tracing::info!("🦀 Server Core Rust berjalan di http://0.0.0.0:8000");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .unwrap();
}
