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
    pub billing_admin_secret: Option<String>,
    pub allow_self_serve_tier_upgrade: bool,
    pub is_production: bool,
    pub gobiz_encryption_key: String,
    pub gobiz_mock_mode: bool,
    pub max_cashier_discount_percent: f64,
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
        // Migrasi nama role lama admin_gudang -> kepala_gudang
        sqlx::query("UPDATE users SET role = 'kepala_gudang' WHERE role = 'admin_gudang'")
            .execute(&pool)
            .await
            .expect("Migrasi role kepala_gudang gagal");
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

        // 1e-bis. Kolom tautan produk & audit proses untuk permintaan tambah stok (restok langsung)
        sqlx::query(
            "ALTER TABLE stock_requests ADD COLUMN IF NOT EXISTS product_id INT REFERENCES products(id) ON DELETE SET NULL",
        )
        .execute(&pool)
        .await
        .expect("Migrasi stock_requests.product_id gagal");
        sqlx::query(
            "ALTER TABLE stock_requests ADD COLUMN IF NOT EXISTS diproses_oleh VARCHAR(150)",
        )
        .execute(&pool)
        .await
        .expect("Migrasi stock_requests.diproses_oleh gagal");
        sqlx::query(
            "ALTER TABLE stock_requests ADD COLUMN IF NOT EXISTS waktu_diproses TIMESTAMP",
        )
        .execute(&pool)
        .await
        .expect("Migrasi stock_requests.waktu_diproses gagal");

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

        // Perbarui trigger fungsi omzet agar otomatis me-reset di pergantian bulan maju
        // tanpa menghapus omzet bulan berjalan jika ada transaksi backdated bulan lama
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
                            WHEN v_periode_trx > COALESCE(periode_omzet, '') THEN NEW.total
                            ELSE COALESCE(pendapatan_bulan_ini, 0)
                        END,
                        pengeluaran_bulan_ini = CASE 
                            WHEN COALESCE(periode_omzet, '') = v_periode_trx THEN COALESCE(pengeluaran_bulan_ini, 0)
                            WHEN v_periode_trx > COALESCE(periode_omzet, '') THEN 0
                            ELSE COALESCE(pengeluaran_bulan_ini, 0)
                        END,
                        periode_omzet = CASE
                            WHEN v_periode_trx >= COALESCE(periode_omzet, '') THEN v_periode_trx
                            ELSE periode_omzet
                        END
                    WHERE id = NEW.unit_id;
                END IF;
                RETURN NEW;
            END;
            $$ LANGUAGE plpgsql;"
        )
        .execute(&pool)
        .await.expect("Migrasi database gagal");

        // Perbarui view_ringkasan_unit_usaha (pre-aggregated agar bebas Cartesian fan-out)
        sqlx::query(
            "CREATE OR REPLACE VIEW view_ringkasan_unit_usaha AS
             SELECT
                 u.id AS unit_id,
                 u.owner_id,
                 u.nama AS nama_unit,
                 u.jenis_usaha,
                 u.lokasi,
                 u.kategori_portofolio,
                 u.has_pos,
                 u.status,
                 COALESCE(tx.total_omzet, 0) AS total_omzet,
                 COALESCE(tx.total_transaksi, 0) AS total_transaksi,
                 COALESCE(inv.total_item_terdaftar, 0) AS total_item_terdaftar,
                 COALESCE(inv.jumlah_stok_kritis, 0) AS jumlah_stok_kritis
             FROM business_units u
             LEFT JOIN (
                 SELECT
                     unit_id,
                     COALESCE(SUM(CASE WHEN status = 'selesai' THEN total ELSE 0 END), 0) AS total_omzet,
                     COUNT(*) AS total_transaksi
                 FROM transactions
                 GROUP BY unit_id
             ) tx ON tx.unit_id = u.id
             LEFT JOIN (
                 SELECT
                     i.unit_id,
                     COUNT(DISTINCT i.product_id) AS total_item_terdaftar,
                     COALESCE(
                         SUM(
                             CASE
                                 WHEN LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'
                                      AND i.qty <= i.min_stock
                                 THEN 1
                                 ELSE 0
                             END
                         ),
                         0
                     ) AS jumlah_stok_kritis
                 FROM inventories i
                 JOIN products p ON p.id = i.product_id
                 GROUP BY i.unit_id
             ) inv ON inv.unit_id = u.id",
        )
        .execute(&pool)
        .await
        .expect("Migrasi view_ringkasan_unit_usaha gagal");

        // Perbarui view_produk_stok_kritis agar mengecualikan item bertipe 'jasa'
        sqlx::query(
            "CREATE OR REPLACE VIEW view_produk_stok_kritis AS
             SELECT
                 i.id AS inventory_id,
                 i.unit_id,
                 u.nama AS nama_unit,
                 p.id AS product_id,
                 p.nama AS nama_produk,
                 p.sku,
                 p.harga_jual,
                 p.harga_beli,
                 i.qty AS stok_saat_ini,
                 i.min_stock AS batas_minimum,
                 (i.min_stock - i.qty) AS kebutuhan_restok
             FROM inventories i
             JOIN products p ON i.product_id = p.id
             JOIN business_units u ON i.unit_id = u.id
             WHERE i.qty <= i.min_stock
               AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'",
        )
        .execute(&pool)
        .await
        .expect("Migrasi view_produk_stok_kritis gagal");

        // 1g-bis. Pastikan constraint stok non-negatif & fungsi/prosedur checkout selalu menghormati reserved_qty + agregasi deterministik
        sqlx::query(
            "DO $$ BEGIN
                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint WHERE conname = 'ck_inventories_qty_nonneg'
                ) THEN
                    ALTER TABLE inventories
                        ADD CONSTRAINT ck_inventories_qty_nonneg CHECK (qty >= 0) NOT VALID;
                END IF;
                IF NOT EXISTS (
                    SELECT 1 FROM pg_constraint WHERE conname = 'ck_inventories_qty_ge_reserved'
                ) THEN
                    ALTER TABLE inventories
                        ADD CONSTRAINT ck_inventories_qty_ge_reserved CHECK (qty >= reserved_qty) NOT VALID;
                END IF;
                BEGIN
                    ALTER TABLE inventories VALIDATE CONSTRAINT ck_inventories_qty_nonneg;
                    ALTER TABLE inventories VALIDATE CONSTRAINT ck_inventories_qty_ge_reserved;
                EXCEPTION WHEN check_violation THEN
                    NULL;
                END;
            END $$;",
        )
        .execute(&pool)
        .await
        .expect("Migrasi constraint inventories gagal");

        sqlx::query(
            "CREATE OR REPLACE FUNCTION fn_cek_ketersediaan_stok(
                p_unit_id INT,
                p_product_id INT,
                p_qty INT
            ) RETURNS BOOLEAN AS $$
            DECLARE
                v_stok_bebas INT;
            BEGIN
                SELECT (qty - reserved_qty) INTO v_stok_bebas
                FROM inventories
                WHERE unit_id = p_unit_id AND product_id = p_product_id
                FOR UPDATE;

                IF v_stok_bebas IS NULL OR v_stok_bebas < p_qty THEN
                    RETURN FALSE;
                END IF;
                RETURN TRUE;
            END;
            $$ LANGUAGE plpgsql;",
        )
        .execute(&pool)
        .await
        .expect("Migrasi fn_cek_ketersediaan_stok gagal");

        sqlx::query(
            "CREATE OR REPLACE PROCEDURE sp_proses_checkout_kasir(
                IN p_unit_id INT,
                IN p_kasir_id INT,
                IN p_metode_bayar VARCHAR,
                IN p_items JSONB,
                IN p_customer_name VARCHAR,
                IN p_notes TEXT,
                IN p_operation_mode VARCHAR,
                IN p_diskon_nominal NUMERIC,
                OUT p_trx_id INT,
                OUT p_total_bayar NUMERIC(14,2),
                OUT p_status_out VARCHAR,
                OUT p_pesan_out TEXT
            )
            AS $$
            DECLARE
                item JSONB;
                agg_item RECORD;
                v_prod_id INT;
                v_qty INT;
                v_harga NUMERIC(14,2);
                v_harga_beli NUMERIC(14,2);
                v_diskon_item NUMERIC(14,2);
                v_subtotal NUMERIC(14,2);
                v_unit_ada BOOLEAN;
                v_is_tunai BOOLEAN;
                v_tipe VARCHAR(30);
                v_custom_nama VARCHAR(150);
                v_durasi INT;
                v_unit_durasi VARCHAR(20);
                v_catatan TEXT;
            BEGIN
                SELECT has_pos INTO v_unit_ada FROM business_units WHERE id = p_unit_id AND status = true;
                IF v_unit_ada IS NULL THEN
                    p_status_out := 'error';
                    p_pesan_out := 'Unit usaha tidak ditemukan atau sedang non-aktif!';
                    RETURN;
                END IF;
                IF NOT v_unit_ada THEN
                    p_status_out := 'error';
                    p_pesan_out := 'Fitur Kasir POS sedang dinonaktifkan pada unit usaha ini.';
                    RETURN;
                END IF;

                FOR agg_item IN
                    SELECT
                        (elem->>'product_id')::INT AS product_id,
                        SUM(COALESCE((elem->>'qty')::BIGINT, 1)) AS total_qty
                    FROM jsonb_array_elements(p_items) AS elem
                    LEFT JOIN products p ON p.id = (elem->>'product_id')::INT
                    WHERE COALESCE((elem->>'product_id')::INT, 0) > 0
                      AND LOWER(COALESCE(
                            CASE WHEN LOWER(COALESCE(p.kategori, '')) IN ('barang', 'rental', 'jasa') THEN p.kategori ELSE NULL END,
                            elem->>'tipe',
                            'barang'
                          )) IN ('barang', 'rental')
                    GROUP BY (elem->>'product_id')::INT
                    ORDER BY (elem->>'product_id')::INT ASC
                LOOP
                    IF agg_item.total_qty <= 0
                       OR agg_item.total_qty > 2147483647
                       OR NOT fn_cek_ketersediaan_stok(p_unit_id, agg_item.product_id, agg_item.total_qty::INT) THEN
                        p_status_out := 'error';
                        p_pesan_out := 'Gagal: Stok bebas untuk produk ID #' || agg_item.product_id || ' tidak mencukupi!';
                        RETURN;
                    END IF;
                END LOOP;

                p_total_bayar := fn_hitung_total_belanja(p_items, COALESCE(p_diskon_nominal, 0));

                INSERT INTO transactions (
                    unit_id, kasir_id, tanggal, total, metode_bayar, status,
                    customer_name, notes, operation_mode, created_at
                ) VALUES (
                    p_unit_id, p_kasir_id, now(), p_total_bayar, p_metode_bayar, 'selesai',
                    NULLIF(BTRIM(COALESCE(p_customer_name, '')), ''),
                    NULLIF(BTRIM(COALESCE(p_notes, '')), ''),
                    COALESCE(NULLIF(BTRIM(p_operation_mode), ''), 'fleksibel'),
                    now()
                )
                RETURNING id INTO p_trx_id;

                FOR item IN SELECT * FROM jsonb_array_elements(p_items)
                LOOP
                    v_prod_id := NULLIF(COALESCE((item->>'product_id')::INT, 0), 0);
                    v_qty := COALESCE((item->>'qty')::INT, 1);
                    v_harga := (item->>'harga_satuan')::NUMERIC;
                    v_harga_beli := 0;
                    v_tipe := COALESCE(item->>'tipe', 'barang');
                    IF v_prod_id IS NOT NULL THEN
                        SELECT
                            COALESCE(harga_beli, 0),
                            CASE
                                WHEN LOWER(COALESCE(kategori, '')) = 'jasa' THEN 'jasa'
                                WHEN LOWER(COALESCE(kategori, '')) = 'rental' THEN 'rental'
                                ELSE 'barang'
                            END
                        INTO v_harga_beli, v_tipe
                        FROM products
                        WHERE id = v_prod_id;
                    END IF;
                    v_diskon_item := COALESCE((item->>'diskon')::NUMERIC, 0);
                    v_subtotal := GREATEST((v_harga * v_qty) - v_diskon_item, 0);
                    v_custom_nama := item->>'nama';
                    v_durasi := COALESCE((item->>'durasi')::INT, 1);
                    v_unit_durasi := item->>'unit_durasi';
                    v_catatan := item->>'catatan';

                    INSERT INTO transaction_items (
                        trx_id, product_id, item_name, item_type, qty, harga_satuan, harga_beli_saat_transaksi, diskon, subtotal, rental_duration, duration_unit, notes, created_at
                    ) VALUES (
                        p_trx_id, v_prod_id, v_custom_nama, v_tipe, v_qty, v_harga, COALESCE(v_harga_beli, 0), v_diskon_item, v_subtotal, v_durasi, v_unit_durasi, v_catatan, now()
                    );

                    IF LOWER(v_tipe) = 'rental' THEN
                        INSERT INTO rental_service_orders (
                            trx_id, unit_id, product_id, item_name, order_type, customer_name,
                            start_time, expected_end_time, duration, duration_unit, qty, status, notes, created_at
                        ) VALUES (
                            p_trx_id, p_unit_id, v_prod_id, COALESCE(v_custom_nama, 'Barang Sewa'), 'rental',
                            NULLIF(BTRIM(COALESCE(p_customer_name, '')), ''),
                            now(),
                            CASE
                                WHEN LOWER(v_unit_durasi) = 'hari' THEN now() + (v_durasi || ' days')::INTERVAL
                                WHEN LOWER(v_unit_durasi) = 'minggu' THEN now() + (v_durasi || ' weeks')::INTERVAL
                                WHEN LOWER(v_unit_durasi) = 'bulan' THEN now() + (v_durasi || ' months')::INTERVAL
                                WHEN LOWER(v_unit_durasi) = 'menit' THEN now() + (v_durasi || ' minutes')::INTERVAL
                                ELSE now() + (v_durasi || ' hours')::INTERVAL
                            END,
                            v_durasi, COALESCE(v_unit_durasi, 'hari'), v_qty, 'active', v_catatan, now()
                        );
                    ELSIF LOWER(v_tipe) = 'jasa' THEN
                        INSERT INTO rental_service_orders (
                            trx_id, unit_id, product_id, item_name, order_type, customer_name,
                            start_time, expected_end_time, duration, duration_unit, qty, status, notes, created_at
                        ) VALUES (
                            p_trx_id, p_unit_id, v_prod_id, COALESCE(v_custom_nama, 'Layanan Jasa'), 'service',
                            NULLIF(BTRIM(COALESCE(p_customer_name, '')), ''),
                            now(),
                            CASE
                                WHEN LOWER(v_unit_durasi) = 'hari' THEN now() + (v_durasi || ' days')::INTERVAL
                                WHEN LOWER(v_unit_durasi) = 'minggu' THEN now() + (v_durasi || ' weeks')::INTERVAL
                                WHEN LOWER(v_unit_durasi) = 'bulan' THEN now() + (v_durasi || ' months')::INTERVAL
                                WHEN LOWER(v_unit_durasi) = 'menit' THEN now() + (v_durasi || ' minutes')::INTERVAL
                                ELSE now() + (v_durasi || ' hours')::INTERVAL
                            END,
                            v_durasi, COALESCE(v_unit_durasi, 'hari'), v_qty, 'in_progress', v_catatan, now()
                        );
                    END IF;
                END LOOP;

                v_is_tunai := (LOWER(p_metode_bayar) LIKE '%tunai%' OR LOWER(p_metode_bayar) LIKE '%cash%');
                UPDATE cashier_shifts
                SET
                    total_penjualan_tunai = total_penjualan_tunai + CASE WHEN v_is_tunai THEN p_total_bayar ELSE 0 END,
                    total_penjualan_non_tunai = total_penjualan_non_tunai + CASE WHEN NOT v_is_tunai THEN p_total_bayar ELSE 0 END,
                    total_transaksi = total_transaksi + 1
                WHERE unit_id = p_unit_id AND status = 'open';

                INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
                VALUES (
                    (SELECT owner_id FROM business_units WHERE id = p_unit_id),
                    (SELECT COALESCE(nama, 'Kasir') FROM users WHERE id = p_kasir_id),
                    'kasir',
                    'Checkout POS',
                    'Kasir',
                    'Unit #' || p_unit_id,
                    'Transaksi #' || p_trx_id || ' sukses senilai Rp ' || p_total_bayar || ' via ' || p_metode_bayar,
                    now()
                );

                p_status_out := 'success';
                p_pesan_out := 'Transaksi checkout kasir berhasil diselesaikan!';
            END;
            $$ LANGUAGE plpgsql;",
        )
        .execute(&pool)
        .await
        .expect("Migrasi sp_proses_checkout_kasir gagal");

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
                unique_code INT NOT NULL CHECK (unique_code BETWEEN 0 AND 99),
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
            "ALTER TABLE qris_payments ADD COLUMN IF NOT EXISTS gobiz_merchant_id VARCHAR(120)",
        )
        .execute(&pool)
        .await
        .expect("Gagal menambah kolom gobiz_merchant_id pada qris_payments");
        sqlx::query(
            "ALTER TABLE qris_payments ADD COLUMN IF NOT EXISTS stock_reserved BOOLEAN NOT NULL DEFAULT false",
        )
        .execute(&pool)
        .await
        .expect("Gagal menambah kolom stock_reserved pada qris_payments");
        sqlx::query(
            "UPDATE qris_payments q
             SET gobiz_merchant_id = c.gobiz_merchant_id
             FROM unit_gobiz_configs c
             WHERE q.gobiz_merchant_id IS NULL
               AND q.status = 'pending'
               AND c.unit_id = q.unit_id
               AND c.owner_id = q.owner_id
               AND c.gobiz_merchant_id IS NOT NULL",
        )
        .execute(&pool)
        .await
        .expect("Gagal backfill gobiz_merchant_id qris_payments");
        sqlx::query("DROP INDEX IF EXISTS uq_qris_pending_unit_amount")
            .execute(&pool)
            .await
            .expect("Gagal menghapus index lama uq_qris_pending_unit_amount");
        sqlx::query(
            "CREATE UNIQUE INDEX IF NOT EXISTS uq_qris_pending_merchant_amount
             ON qris_payments(owner_id, COALESCE(gobiz_merchant_id, 'unit:' || unit_id::text), total_amount)
             WHERE status = 'pending'",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat unique partial index merchant qris_payments");
        // Izinkan unique_code = 0 untuk mode Tagih via QRIS nominal persis pada DB yang sudah ada
        sqlx::query(
            "ALTER TABLE qris_payments DROP CONSTRAINT IF EXISTS qris_payments_unique_code_check",
        )
        .execute(&pool)
        .await
        .expect("Gagal memperbarui constraint unique_code qris_payments");
        sqlx::query(
            "ALTER TABLE qris_payments ADD CONSTRAINT qris_payments_unique_code_check CHECK (unique_code BETWEEN 0 AND 99)",
        )
        .execute(&pool)
        .await
        .expect("Gagal menambahkan constraint unique_code 0..99 qris_payments");

        // 1i. Index kinerja kritis & pengamanan konkurensi shift kasir (Fase 2A)
        for idx_sql in [
            "CREATE INDEX IF NOT EXISTS ix_cashier_shifts_unit_waktu ON cashier_shifts(unit_id, waktu_buka DESC)",
            "CREATE INDEX IF NOT EXISTS ix_stock_movements_inventory_id ON stock_movements(inventory_id)",
            "CREATE INDEX IF NOT EXISTS ix_stock_movements_transfer_asal ON stock_movements(unit_asal_id, id DESC) WHERE tipe = 'transfer'",
            "CREATE INDEX IF NOT EXISTS ix_stock_movements_transfer_tujuan ON stock_movements(unit_tujuan_id, id DESC) WHERE tipe = 'transfer'",
            "CREATE INDEX IF NOT EXISTS ix_stock_requests_owner_unit_id ON stock_requests(owner_id, unit_id, id DESC)",
            "CREATE INDEX IF NOT EXISTS ix_stock_opnames_owner_unit_id ON stock_opnames(owner_id, unit_id, id DESC)",
            "CREATE INDEX IF NOT EXISTS ix_transaction_items_product_id ON transaction_items(product_id)",
            "CREATE INDEX IF NOT EXISTS ix_transaction_refunds_unit_created ON transaction_refunds(unit_id, created_at)",
            "CREATE INDEX IF NOT EXISTS ix_transaction_refunds_owner_created ON transaction_refunds(owner_id, created_at)",
            "CREATE INDEX IF NOT EXISTS ix_transactions_unit_status_tanggal ON transactions(unit_id, status, tanggal DESC)",
            "CREATE INDEX IF NOT EXISTS ix_transactions_kasir_id ON transactions(kasir_id)",
            "CREATE INDEX IF NOT EXISTS ix_audit_logs_owner_id_desc ON audit_logs(owner_id, id DESC)",
            "CREATE INDEX IF NOT EXISTS ix_rental_service_orders_trx_id ON rental_service_orders(trx_id)",
            "CREATE INDEX IF NOT EXISTS ix_user_units_unit_user ON user_units(unit_id, user_id)",
            "CREATE INDEX IF NOT EXISTS ix_users_owner_id ON users(owner_id) WHERE owner_id IS NOT NULL",
            "CREATE INDEX IF NOT EXISTS ix_unit_gobiz_configs_merchant ON unit_gobiz_configs(gobiz_merchant_id) WHERE gobiz_merchant_id IS NOT NULL",
            "CREATE INDEX IF NOT EXISTS ix_qris_payments_trx_id ON qris_payments(trx_id) WHERE trx_id IS NOT NULL",
        ] {
            sqlx::query(idx_sql)
                .execute(&pool)
                .await
                .expect("Gagal membuat index migrasi Fase 2A");
        }

        // Unique partial indexes dibuat aman terhadap data historis duplikat pada DB lama
        sqlx::query(
            "DO $$ BEGIN
                BEGIN
                    CREATE UNIQUE INDEX IF NOT EXISTS uq_cashier_shifts_unit_open
                        ON cashier_shifts(unit_id) WHERE status = 'open';
                EXCEPTION WHEN unique_violation THEN
                    RAISE NOTICE 'Lewati uq_cashier_shifts_unit_open karena ada shift open duplikat';
                END;
                BEGIN
                    CREATE UNIQUE INDEX IF NOT EXISTS uq_users_lower_email
                        ON users(LOWER(email));
                EXCEPTION WHEN unique_violation THEN
                    RAISE NOTICE 'Lewati uq_users_lower_email karena ada email duplikat beda kapitalisasi';
                END;
            END $$;",
        )
        .execute(&pool)
        .await
        .expect("Gagal membuat unique index Fase 2A");

        sqlx::query(
            "CREATE OR REPLACE PROCEDURE sp_buka_shift_kasir(
                IN p_unit_id INT,
                IN p_kasir_id INT,
                IN p_nama_kasir VARCHAR,
                IN p_modal_awal NUMERIC(14,2),
                OUT p_shift_id INT,
                OUT p_status_out VARCHAR,
                OUT p_pesan_out TEXT
            )
            AS $$
            BEGIN
                BEGIN
                    INSERT INTO cashier_shifts (
                        unit_id, kasir_id, nama_kasir, modal_awal, total_penjualan_tunai, total_penjualan_non_tunai, total_transaksi, waktu_buka, status
                    ) VALUES (
                        p_unit_id, p_kasir_id, p_nama_kasir, p_modal_awal, 0, 0, 0, now(), 'open'
                    ) RETURNING id INTO p_shift_id;
                EXCEPTION WHEN unique_violation THEN
                    p_shift_id := NULL;
                    p_status_out := 'error';
                    p_pesan_out := 'Masih ada shift kasir yang terbuka pada unit ini. Tutup shift terlebih dahulu.';
                    RETURN;
                END;

                p_status_out := 'success';
                p_pesan_out := 'Shift kasir berhasil dibuka dengan modal awal Rp ' || p_modal_awal;
            END;
            $$ LANGUAGE plpgsql;",
        )
        .execute(&pool)
        .await
        .expect("Migrasi sp_buka_shift_kasir gagal");

        sqlx::query(
            "CREATE OR REPLACE PROCEDURE sp_tutup_shift_kasir(
                IN p_shift_id INT,
                IN p_uang_fisik_laci NUMERIC(14,2),
                OUT p_selisih NUMERIC(14,2),
                OUT p_status_out VARCHAR,
                OUT p_pesan_out TEXT
            )
            AS $$
            DECLARE
                v_shift RECORD;
                v_total_seharusnya NUMERIC(14,2);
            BEGIN
                SELECT * INTO v_shift
                FROM cashier_shifts
                WHERE id = p_shift_id AND status = 'open'
                FOR UPDATE;

                IF NOT FOUND THEN
                    p_status_out := 'error';
                    p_pesan_out := 'Shift kasir tidak ditemukan atau sudah ditutup!';
                    RETURN;
                END IF;

                v_total_seharusnya := v_shift.modal_awal + v_shift.total_penjualan_tunai;
                p_selisih := p_uang_fisik_laci - v_total_seharusnya;

                UPDATE cashier_shifts
                SET waktu_tutup = now(), status = 'closed'
                WHERE id = p_shift_id;

                p_status_out := 'success';
                p_pesan_out := 'Shift kasir berhasil ditutup. Total transaksi: ' || v_shift.total_transaksi || ', Selisih laci kas: Rp ' || p_selisih;
            END;
            $$ LANGUAGE plpgsql;",
        )
        .execute(&pool)
        .await
        .expect("Migrasi sp_tutup_shift_kasir gagal");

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

        let billing_admin_secret = std::env::var("BILLING_ADMIN_SECRET")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let allow_self_serve_tier_upgrade = !is_production
            && std::env::var("ALLOW_SELF_SERVE_TIER_UPGRADE")
                .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
                .unwrap_or(false);

        let gobiz_encryption_key = {
            let env_key = std::env::var("GOBIZ_ENCRYPTION_KEY")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty());
            if is_production {
                let key = env_key.expect(
                    "Startup ditolak (APP_ENV=production): GOBIZ_ENCRYPTION_KEY wajib diatur terpisah dari JWT_SECRET (minimal 32 karakter).",
                );
                if key.chars().count() < 32 || key == jwt_secret {
                    panic!(
                        "Startup ditolak (APP_ENV=production): GOBIZ_ENCRYPTION_KEY harus minimal 32 karakter dan tidak boleh sama dengan JWT_SECRET."
                    );
                }
                key
            } else {
                env_key.unwrap_or_else(|| jwt_secret.clone())
            }
        };

        let gobiz_mock_mode = !is_production
            && std::env::var("GOBIZ_MOCK_MODE")
                .map(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true" | "yes"))
                .unwrap_or(false);

        let max_cashier_discount_percent = std::env::var("MAX_CASHIER_DISCOUNT_PERCENT")
            .ok()
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && (0.0..=100.0).contains(v))
            .unwrap_or(20.0);

        Self {
            db: pool,
            jwt_secret,
            ai_service_url,
            http,
            rate_limiter: crate::ratelimit::RateLimiter::new(),
            auth_config: crate::ratelimit::AuthSecurityConfig::from_env(),
            metrics: crate::observability::AppMetrics::new(),
            metrics_bearer_token,
            billing_admin_secret,
            allow_self_serve_tier_upgrade,
            is_production,
            gobiz_encryption_key,
            gobiz_mock_mode,
            max_cashier_discount_percent,
            qris_watcher_notify: Arc::new(Notify::new()),
        }
    }
}
