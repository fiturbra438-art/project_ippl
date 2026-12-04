use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::Notify;

pub struct AppState {
    pub db: PgPool,
    pub jwt_secret: String,
    pub ai_service_url: Option<String>,
    pub http: reqwest::Client,
    pub rate_limiter: crate::ratelimit::RateLimiter,
    pub auth_config: crate::ratelimit::AuthSecurityConfig,
    pub metrics: crate::observability::AppMetrics,
    pub metrics_bearer_token: Option<String>,
    pub is_production: bool,
    pub gobiz_encryption_key: String,
    pub gobiz_mock_mode: bool,
    pub qris_watcher_notify: Arc<Notify>,
}

impl AppState {
    pub async fn new(pool: PgPool) -> Self {
        // Jangan membuat akun demo/backdoor otomatis di lingkungan mana pun.
        // Akun owner harus dibuat melalui proses registrasi yang tersimpan di DB.

        // 1. Tambahkan kolom owner_id pada tabel users jika belum ada (multi-tenant support)
        sqlx::query("ALTER TABLE users ADD COLUMN IF NOT EXISTS owner_id INT REFERENCES users(id) ON DELETE CASCADE")
            .execute(&pool)
            .await.expect("Migrasi database gagal");

        // 1b. Tambahkan kolom dynamic OTP dan masa kedaluwarsa pada tabel users
        sqlx::query("ALTER TABLE users ADD COLUMN IF NOT EXISTS otp_code VARCHAR(10)")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE users ADD COLUMN IF NOT EXISTS otp_expires_at TIMESTAMP")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE users ADD COLUMN IF NOT EXISTS otp_attempts INT NOT NULL DEFAULT 0",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        // 1c. Migrasi skema kasir fleksibel (Rental, Jasa, Custom Note & Duration) pada tabel transactions & transaction_items
        sqlx::query("ALTER TABLE transactions ADD COLUMN IF NOT EXISTS customer_name VARCHAR(150)")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transactions ADD COLUMN IF NOT EXISTS notes TEXT")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transactions ADD COLUMN IF NOT EXISTS operation_mode VARCHAR(30) DEFAULT 'fleksibel'")
            .execute(&pool)
            .await.expect("Migrasi database gagal");

        sqlx::query("ALTER TABLE transaction_items ALTER COLUMN product_id DROP NOT NULL")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS item_name VARCHAR(150)",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS item_type VARCHAR(30) DEFAULT 'barang'")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS rental_duration INT DEFAULT 1",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS duration_unit VARCHAR(20) DEFAULT 'jam'")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS notes TEXT")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS harga_beli_saat_transaksi NUMERIC(14,2) NOT NULL DEFAULT 0")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE transaction_items ADD COLUMN IF NOT EXISTS diskon NUMERIC(14,2) NOT NULL DEFAULT 0")
            .execute(&pool)
            .await.expect("Migrasi database gagal");

        // 1d. Tabel Lifecycle Rental & Jasa (Active Orders, Status Pengerjaan & Pengembalian Sewa)
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS rental_service_orders (
                id SERIAL PRIMARY KEY,
                trx_id INT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
                unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
                product_id INT REFERENCES products(id) ON DELETE SET NULL,
                item_name VARCHAR(150) NOT NULL,
                order_type VARCHAR(30) NOT NULL,
                customer_name VARCHAR(150),
                start_time TIMESTAMP NOT NULL DEFAULT now(),
                expected_end_time TIMESTAMP NOT NULL,
                actual_end_time TIMESTAMP,
                duration INT NOT NULL DEFAULT 1,
                duration_unit VARCHAR(20) NOT NULL DEFAULT 'jam',
                qty INT NOT NULL DEFAULT 1,
                status VARCHAR(30) NOT NULL,
                assigned_staff VARCHAR(100),
                deposit_amount NUMERIC(14,2) DEFAULT 0,
                penalty_fee NUMERIC(14,2) DEFAULT 0,
                notes TEXT,
                created_at TIMESTAMP NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        sqlx::query("CREATE INDEX IF NOT EXISTS ix_rental_service_unit_status ON rental_service_orders(unit_id, status)")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query("CREATE INDEX IF NOT EXISTS ix_rental_service_product_active ON rental_service_orders(product_id, status)")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE rental_service_orders ADD COLUMN IF NOT EXISTS qty INT NOT NULL DEFAULT 1",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        // 1e. Status & waktu terima untuk mutasi transfer stok
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS status VARCHAR(20) NOT NULL DEFAULT 'diterima'")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS waktu_terima TIMESTAMP")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE inventories ADD COLUMN IF NOT EXISTS reserved_qty INT NOT NULL DEFAULT 0",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS diminta_oleh INT REFERENCES users(id) ON DELETE SET NULL")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS disetujui_oleh INT REFERENCES users(id) ON DELETE SET NULL")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS waktu_persetujuan TIMESTAMP",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS dikirim_oleh INT REFERENCES users(id) ON DELETE SET NULL")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS waktu_pengiriman TIMESTAMP",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS diterima_oleh INT REFERENCES users(id) ON DELETE SET NULL")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS ditolak_oleh INT REFERENCES users(id) ON DELETE SET NULL")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS waktu_penolakan TIMESTAMP",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS alasan_penolakan TEXT")
            .execute(&pool)
            .await
            .expect("Migrasi database gagal");
        sqlx::query("ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS dibatalkan_oleh INT REFERENCES users(id) ON DELETE SET NULL")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "ALTER TABLE stock_movements ADD COLUMN IF NOT EXISTS waktu_pembatalan TIMESTAMP",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        // 1f. Kolom periode_omzet dan sinkronisasi casing kategori_portofolio di business_units
        sqlx::query("ALTER TABLE business_units ADD COLUMN IF NOT EXISTS periode_omzet VARCHAR(7) NOT NULL DEFAULT to_char(CURRENT_DATE, 'YYYY-MM')")
            .execute(&pool)
            .await.expect("Migrasi database gagal");
        sqlx::query(
            "UPDATE business_units SET kategori_portofolio = CASE LOWER(kategori_portofolio)
                WHEN 'star' THEN 'Star'
                WHEN 'cash_cow' THEN 'Cash Cow'
                WHEN 'cash cow' THEN 'Cash Cow'
                WHEN 'question_mark' THEN 'Question Mark'
                WHEN 'question mark' THEN 'Question Mark'
                WHEN 'dog' THEN 'Dog'
                ELSE COALESCE(kategori_portofolio, 'Star')
            END",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        // Reset omzet bulanan jika periode_omzet berbeda dengan bulan berjalan
        sqlx::query(
            "UPDATE business_units
             SET pendapatan_bulan_ini = 0,
                 pengeluaran_bulan_ini = 0,
                 periode_omzet = to_char(CURRENT_DATE, 'YYYY-MM')
             WHERE COALESCE(periode_omzet, '') <> to_char(CURRENT_DATE, 'YYYY-MM')",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS transaction_refunds (
                id SERIAL PRIMARY KEY,
                transaction_id INT NOT NULL REFERENCES transactions(id) ON DELETE RESTRICT,
                owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
                jenis VARCHAR(20) NOT NULL CHECK (jenis IN ('refund', 'void')),
                status VARCHAR(20) NOT NULL DEFAULT 'selesai',
                alasan TEXT NOT NULL,
                jumlah NUMERIC(14,2) NOT NULL CHECK (jumlah > 0),
                aktor_id INT REFERENCES users(id) ON DELETE SET NULL,
                aktor VARCHAR(150) NOT NULL,
                created_at TIMESTAMP NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel transaction_refunds");
        sqlx::query(
            "ALTER TABLE transaction_refunds ADD COLUMN IF NOT EXISTS idempotency_key VARCHAR(80)",
        )
        .execute(&pool)
        .await
        .expect("Gagal menambahkan idempotency key refund");
        sqlx::query(
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_transaction_refunds_idempotency
             ON transaction_refunds(transaction_id, idempotency_key)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat unique index idempotency refund");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_transaction_refunds_transaction
             ON transaction_refunds(transaction_id, created_at)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat index transaction_refunds");
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS transaction_refund_items (
                id SERIAL PRIMARY KEY,
                refund_id INT NOT NULL REFERENCES transaction_refunds(id) ON DELETE RESTRICT,
                transaction_item_id INT NOT NULL REFERENCES transaction_items(id) ON DELETE RESTRICT,
                product_id INT REFERENCES products(id) ON DELETE SET NULL,
                item_name VARCHAR(150) NOT NULL,
                item_type VARCHAR(30) NOT NULL,
                harga_beli_saat_refund NUMERIC(14,2) NOT NULL DEFAULT 0,
                qty INT NOT NULL CHECK (qty > 0),
                jumlah NUMERIC(14,2) NOT NULL CHECK (jumlah > 0),
                UNIQUE (refund_id, transaction_item_id)
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel transaction_refund_items");
        sqlx::query(
            "ALTER TABLE transaction_refund_items ADD COLUMN IF NOT EXISTS harga_beli_saat_refund NUMERIC(14,2) NOT NULL DEFAULT 0",
        )
        .execute(&pool)
        .await
        .expect("Gagal menambahkan HPP refund");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_transaction_refund_items_source
             ON transaction_refund_items(transaction_item_id)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat index transaction_refund_items");

        // 1g. Tabel Riwayat Percakapan AI & Tindak Lanjut Anomali AI
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS chat_sessions (
                id SERIAL PRIMARY KEY,
                owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                title TEXT NOT NULL DEFAULT 'Percakapan',
                waktu_mulai TIMESTAMP NOT NULL DEFAULT now(),
                created_at TIMESTAMP NOT NULL DEFAULT now(),
                updated_at TIMESTAMP NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel chat_sessions");
        sqlx::query(
            "ALTER TABLE chat_sessions ADD COLUMN IF NOT EXISTS title TEXT NOT NULL DEFAULT 'Percakapan'",
        )
        .execute(&pool)
        .await
        .expect("Gagal memastikan kolom title di chat_sessions");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_chat_sessions_owner_id ON chat_sessions(owner_id, id DESC)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat index chat_sessions");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS chat_messages (
                id SERIAL PRIMARY KEY,
                session_id INT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
                peran VARCHAR(30) NOT NULL CHECK (peran IN ('user', 'assistant')),
                isi TEXT NOT NULL,
                sumber_data JSONB,
                waktu TIMESTAMP NOT NULL DEFAULT now(),
                created_at TIMESTAMP NOT NULL DEFAULT now(),
                updated_at TIMESTAMP NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel chat_messages");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_chat_messages_session_id ON chat_messages(session_id, id ASC)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat index chat_messages");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS ai_anomaly_resolutions (
                id SERIAL PRIMARY KEY,
                owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                anomaly_key VARCHAR(160) NOT NULL,
                resolved_by VARCHAR(150) NOT NULL,
                resolved_at TIMESTAMP NOT NULL DEFAULT now(),
                UNIQUE (owner_id, anomaly_key)
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel ai_anomaly_resolutions");

        sqlx::query(
            "ALTER TABLE stock_opnames ADD COLUMN IF NOT EXISTS product_id INT REFERENCES products(id) ON DELETE SET NULL",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        sqlx::query(
            "DO $$ BEGIN
                IF EXISTS (
                    SELECT 1 FROM pg_constraint
                    WHERE conname = 'transaction_refund_items_jumlah_check'
                      AND pg_get_constraintdef(oid) LIKE '%jumlah > 0%'
                ) THEN
                    ALTER TABLE transaction_refund_items DROP CONSTRAINT transaction_refund_items_jumlah_check;
                    ALTER TABLE transaction_refund_items ADD CONSTRAINT transaction_refund_items_jumlah_check CHECK (jumlah >= 0);
                END IF;
            END $$;",
        )
        .execute(&pool)
        .await
        .expect("Migrasi database gagal");

        // Perbarui trigger fungsi omzet agar otomatis me-reset di pergantian bulan
        sqlx::query(
            "CREATE OR REPLACE FUNCTION trg_fn_update_omzet_unit() 
            RETURNS TRIGGER AS $$
            DECLARE
                v_periode_trx VARCHAR(7);
            BEGIN
                IF NEW.status = 'selesai' THEN
                    v_periode_trx := to_char(COALESCE(NEW.tanggal, now()), 'YYYY-MM');
                    UPDATE business_units 
                    SET 
                        pendapatan_bulan_ini = CASE 
                            WHEN COALESCE(periode_omzet, '') = v_periode_trx THEN COALESCE(pendapatan_bulan_ini, 0) + NEW.total
                            ELSE NEW.total
                        END,
                        pengeluaran_bulan_ini = CASE 
                            WHEN COALESCE(periode_omzet, '') = v_periode_trx THEN COALESCE(pengeluaran_bulan_ini, 0)
                            ELSE 0
                        END,
                        periode_omzet = v_periode_trx
                    WHERE id = NEW.unit_id;
                END IF;
                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql;"
        )
        .execute(&pool)
        .await.expect("Migrasi database gagal");

        // 1h. Tabel Konfigurasi QRIS GoBiz per-Unit & Sesi Pembayaran QRIS Kasir
        sqlx::query(
            "CREATE TABLE IF NOT EXISTS unit_gobiz_configs (
                id SERIAL PRIMARY KEY,
                owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                unit_id INT NOT NULL UNIQUE REFERENCES business_units(id) ON DELETE CASCADE,
                qris_static_string TEXT,
                gobiz_phone VARCHAR(30),
                gobiz_merchant_id VARCHAR(80),
                gobiz_merchant_name VARCHAR(150),
                access_token_enc TEXT,
                refresh_token_enc TEXT,
                otp_token_enc TEXT,
                otp_requested_at TIMESTAMP,
                auth_status VARCHAR(30) NOT NULL DEFAULT 'unconfigured'
                    CHECK (auth_status IN ('unconfigured', 'otp_pending', 'connected', 'expired')),
                poll_interval_secs INT NOT NULL DEFAULT 6 CHECK (poll_interval_secs >= 5),
                last_error TEXT,
                last_polled_at TIMESTAMP,
                updated_at TIMESTAMP NOT NULL DEFAULT now(),
                created_at TIMESTAMP NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel unit_gobiz_configs");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_unit_gobiz_configs_owner ON unit_gobiz_configs(owner_id)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat index unit_gobiz_configs");

        sqlx::query(
            "CREATE TABLE IF NOT EXISTS qris_payments (
                id BIGSERIAL PRIMARY KEY,
                payment_code VARCHAR(40) NOT NULL UNIQUE,
                owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
                kasir_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                base_amount NUMERIC(14,2) NOT NULL CHECK (base_amount > 0),
                unique_code INT NOT NULL CHECK (unique_code BETWEEN 1 AND 99),
                total_amount NUMERIC(14,2) NOT NULL CHECK (total_amount > 0),
                qris_payload TEXT NOT NULL,
                cart_snapshot JSONB NOT NULL,
                status VARCHAR(20) NOT NULL DEFAULT 'pending'
                    CHECK (status IN ('pending', 'paid', 'expired', 'cancelled', 'failed')),
                gobiz_tx_id VARCHAR(120) UNIQUE,
                trx_id INT REFERENCES transactions(id) ON DELETE SET NULL,
                confirmed_by VARCHAR(30),
                expires_at TIMESTAMP NOT NULL,
                paid_at TIMESTAMP,
                created_at TIMESTAMP NOT NULL DEFAULT now()
            )",
        )
        .execute(&pool)
        .await
        .expect("Gagal memigrasikan tabel qris_payments");
        sqlx::query("CREATE INDEX IF NOT EXISTS ix_qris_payments_owner ON qris_payments(owner_id)")
            .execute(&pool)
            .await
            .expect("Gagal membuat index owner qris_payments");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_qris_payments_unit_status ON qris_payments(unit_id, status, expires_at)",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat index unit_status qris_payments");
        sqlx::query(
            "CREATE INDEX IF NOT EXISTS ix_qris_payments_status_expires ON qris_payments(status, expires_at) WHERE status = 'pending'",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat partial index status_expires qris_payments");
        sqlx::query(
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_qris_pending_unit_amount ON qris_payments(unit_id, total_amount) WHERE status = 'pending'",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat unique partial index qris_payments");

        let jwt_secret = std::env::var("JWT_SECRET")
            .expect("JWT_SECRET wajib diatur dan tidak boleh memakai secret default");

        let ai_service_url = std::env::var("AI_SERVICE_URL")
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty());

        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        let metrics_bearer_token = std::env::var("METRICS_BEARER_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let is_production = std::env::var("APP_ENV")
            .map(|v| v.trim().eq_ignore_ascii_case("production"))
            .unwrap_or(false);

        let gobiz_encryption_key = std::env::var("GOBIZ_ENCRYPTION_KEY")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| jwt_secret.clone());

        let gobiz_mock_mode = !is_production
            && std::env::var("GOBIZ_MOCK_MODE")
                .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
                .unwrap_or(false);

        Self {
            db: pool,
            jwt_secret,
            ai_service_url,
            http,
            rate_limiter: crate::ratelimit::RateLimiter::new(),
            auth_config: crate::ratelimit::AuthSecurityConfig::from_env(),
            metrics: crate::observability::AppMetrics::new(),
            metrics_bearer_token,
            is_production,
            gobiz_encryption_key,
            gobiz_mock_mode,
            qris_watcher_notify: Arc::new(Notify::new()),
        }
    }
}
