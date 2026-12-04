use core_backend::{auth::generate_token, build_app, state::AppState};
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::process::Command;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::{Barrier, OnceCell};

static CLUSTER: OnceCell<Result<TestCluster, String>> = OnceCell::const_new();
static NEXT_DB_ID: AtomicUsize = AtomicUsize::new(1);
static COMPLETED_TESTS: AtomicUsize = AtomicUsize::new(0);
const TOTAL_SUITE_TESTS: usize = 13;

const TEST_JWT_SECRET: &str = "integration_test_jwt_secret_minimum_32_characters_safe";

struct TestCluster {
    admin_url: String,
    ephemeral_container: Option<String>,
}

impl TestCluster {
    fn base_url_for_db(&self, db_name: &str) -> String {
        let (prefix, query) = match self.admin_url.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (self.admin_url.as_str(), None),
        };
        let slash_idx = prefix
            .rfind('/')
            .expect("URL PostgreSQL test harus memiliki path database");
        let root = &prefix[..slash_idx];
        match query {
            Some(q) => format!("{root}/{db_name}?{q}"),
            None => format!("{root}/{db_name}"),
        }
    }
}

fn validate_safe_test_url(url: &str) -> Result<(), String> {
    let without_query = url.split('?').next().unwrap_or(url);
    let db_name = without_query.rsplit('/').next().unwrap_or("");
    let lower = db_name.to_lowercase();
    if lower == "usaha_db" || lower.contains("prod") {
        return Err(format!(
            "Menolak menjalankan integration test pada database non-test ('{db_name}'). Gunakan TEST_DATABASE_URL khusus pengujian."
        ));
    }
    Ok(())
}

async fn init_cluster() -> Result<TestCluster, String> {
    if std::env::var("JWT_SECRET").is_err() {
        std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
    }

    if let Ok(raw_url) = std::env::var("TEST_DATABASE_URL") {
        let trimmed = raw_url.trim().to_string();
        if !trimmed.is_empty() {
            validate_safe_test_url(&trimmed)?;
            let pool = PgPoolOptions::new()
                .max_connections(2)
                .acquire_timeout(Duration::from_secs(10))
                .connect(&trimmed)
                .await
                .map_err(|e| format!("Gagal terhubung ke TEST_DATABASE_URL: {e}"))?;
            sqlx::query("SELECT 1")
                .execute(&pool)
                .await
                .map_err(|e| format!("Ping TEST_DATABASE_URL gagal: {e}"))?;
            pool.close().await;
            return Ok(TestCluster {
                admin_url: trimmed,
                ephemeral_container: None,
            });
        }
    }

    // Fallback: jalankan container PostgreSQL test sementara jika Docker tersedia
    let docker_ok = Command::new("docker")
        .arg("info")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !docker_ok {
        return Err(
            "TEST_DATABASE_URL belum diset dan daemon Docker tidak tersedia / diblokir sandbox."
                .to_string(),
        );
    }

    let pid = std::process::id();
    let container_name = format!("ippl_pg_integration_{pid}");
    let _ = Command::new("docker")
        .args(["rm", "-f", &container_name])
        .output();

    // Watchdog in-container: otomatis mematikan postgres (--rm) bila idle tanpa koneksi klien >= 12 detik
    let in_container_script = "docker-entrypoint.sh postgres & pg_pid=$!; idle=0; \
        while kill -0 $pg_pid 2>/dev/null; do sleep 2; \
        active=$(psql -U ippl_test -d postgres -tAc \"SELECT count(*) FROM pg_stat_activity WHERE pid <> pg_backend_pid() AND backend_type = 'client backend'\" 2>/dev/null || echo 1); \
        if [ \"${active:-0}\" -eq 0 ]; then idle=$((idle+2)); else idle=0; fi; \
        if [ $idle -ge 12 ]; then kill -TERM $pg_pid 2>/dev/null || true; break; fi; \
        done; wait $pg_pid";

    let run_out = Command::new("docker")
        .args([
            "run",
            "-d",
            "--rm",
            "--name",
            &container_name,
            "-e",
            "POSTGRES_USER=ippl_test",
            "-e",
            "POSTGRES_PASSWORD=ippl_ephemeral_test_pw",
            "-e",
            "POSTGRES_DB=postgres",
            "-p",
            "127.0.0.1::5432",
            "postgres:16-alpine",
            "sh",
            "-c",
            in_container_script,
        ])
        .output()
        .map_err(|e| format!("Gagal mengeksekusi docker run postgres:16-alpine: {e}"))?;

    if !run_out.status.success() {
        let stderr = String::from_utf8_lossy(&run_out.stderr);
        return Err(format!(
            "Gagal menyalakan container postgres:16-alpine sementara: {}",
            stderr.trim()
        ));
    }

    let port_out = Command::new("docker")
        .args(["port", &container_name, "5432/tcp"])
        .output()
        .map_err(|e| format!("Gagal membaca mapping port container PostgreSQL: {e}"))?;
    let port_stdout = String::from_utf8_lossy(&port_out.stdout);
    let host_port = port_stdout
        .lines()
        .next()
        .and_then(|line| line.rsplit(':').next())
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .ok_or_else(|| format!("Mapping port container tidak valid: {port_stdout}"))?;

    let admin_url =
        format!("postgresql://ippl_test:ippl_ephemeral_test_pw@127.0.0.1:{host_port}/postgres");

    let mut last_err = String::new();
    for _ in 0..80 {
        match PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(Duration::from_secs(2))
            .connect(&admin_url)
            .await
        {
            Ok(pool) => {
                if sqlx::query_scalar::<_, i32>("SELECT 1")
                    .fetch_one(&pool)
                    .await
                    .is_ok()
                {
                    pool.close().await;
                    return Ok(TestCluster {
                        admin_url,
                        ephemeral_container: Some(container_name),
                    });
                }
                pool.close().await;
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }

    let _ = Command::new("docker")
        .args(["rm", "-f", &container_name])
        .output();
    Err(format!(
        "Container PostgreSQL test gagal siap dalam batas waktu: {last_err}"
    ))
}

async fn acquire_cluster_or_skip(test_name: &str) -> Option<&'static TestCluster> {
    let res = CLUSTER.get_or_init(init_cluster).await;
    match res {
        Ok(cluster) => Some(cluster),
        Err(reason) => {
            if std::env::var("CI").is_ok() {
                panic!(
                    "[{test_name}] Integration test wajib berjalan di CI namun terblokir: {reason}"
                );
            }
            eprintln!(
                "[SKIP BLOCKER] [{test_name}] Integration test PostgreSQL dilewati secara eksplisit: {reason}"
            );
            None
        }
    }
}

struct TestHarness {
    db_name: String,
    admin_pool: PgPool,
    pool: PgPool,
    state: Arc<AppState>,
    base_url: String,
    client: Client,
    server_task: tokio::task::JoinHandle<()>,
}

impl TestHarness {
    async fn setup_empty_db(cluster: &TestCluster) -> (String, PgPool, PgPool) {
        let seq = NEXT_DB_ID.fetch_add(1, Ordering::Relaxed);
        let db_name = format!("test_ippl_{}_{}", std::process::id(), seq);

        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(&cluster.admin_url)
            .await
            .expect("Koneksi admin PostgreSQL test harus berhasil");

        sqlx::query(&format!("CREATE DATABASE \"{db_name}\""))
            .execute(&admin_pool)
            .await
            .expect("Pembuatan database terisolasi per-test harus berhasil");

        let db_url = cluster.base_url_for_db(&db_name);
        let pool = PgPoolOptions::new()
            .max_connections(14)
            .connect(&db_url)
            .await
            .expect("Koneksi ke database per-test harus berhasil");

        (db_name, admin_pool, pool)
    }

    async fn spawn(cluster: &TestCluster) -> Self {
        if std::env::var("JWT_SECRET").is_err() {
            std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
        }
        let (db_name, admin_pool, pool) = Self::setup_empty_db(cluster).await;

        let schema_sql = include_str!("../schema_database.sql");
        sqlx::raw_sql(schema_sql)
            .execute(&pool)
            .await
            .expect("Eksekusi schema_database.sql pada DB kosong harus berhasil");

        let state = Arc::new(AppState::new(pool.clone()).await);
        let app = build_app(state.clone(), "http://localhost:8000", None);

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("Bind port lokal ephemeral harus berhasil");
        let addr = listener.local_addr().unwrap();
        let base_url = format!("http://127.0.0.1:{}", addr.port());

        let server_task = tokio::spawn(async move {
            let _ = axum::serve(
                listener,
                app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .await;
        });

        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap();

        Self {
            db_name,
            admin_pool,
            pool,
            state,
            base_url,
            client,
            server_task,
        }
    }

    fn token_for(&self, email: &str, user_id: i64, role: &str, owner_id: i64) -> String {
        let tier = if role == "owner" {
            Some("enterprise".to_string())
        } else {
            None
        };
        generate_token(email, user_id, role, owner_id, tier, &self.state.jwt_secret)
            .expect("Pembuatan JWT test harus berhasil")
    }

    async fn create_owner(&self, nama: &str, email: &str) -> i64 {
        let pw_hash = bcrypt::hash("PasswordKuat123!", 4).unwrap();
        let (id,): (i32,) = sqlx::query_as(
            "INSERT INTO users (nama, email, password_hash, role, aktif, nama_perusahaan, tier, kuota_unit_usaha, sisa_kuota_ai, is_2fa_active)
             VALUES ($1, $2, $3, 'owner', true, 'PT Test Isolasi', 'enterprise', 99, 9999, true)
             RETURNING id",
        )
        .bind(nama)
        .bind(email)
        .bind(pw_hash)
        .fetch_one(&self.pool)
        .await
        .expect("Insert owner test harus berhasil");
        id as i64
    }

    async fn create_unit(&self, owner_id: i64, nama: &str) -> i64 {
        let (id,): (i32,) = sqlx::query_as(
            "INSERT INTO business_units (owner_id, nama, jenis_usaha, lokasi, kategori_portofolio, status, has_pos)
             VALUES ($1, $2, 'Retail', 'Jl. Test', 'Star', true, true)
             RETURNING id",
        )
        .bind(owner_id as i32)
        .bind(nama)
        .fetch_one(&self.pool)
        .await
        .expect("Insert unit usaha test harus berhasil");
        id as i64
    }

    #[allow(clippy::too_many_arguments)]
    async fn create_product_with_stock(
        &self,
        owner_id: i64,
        unit_id: i64,
        sku: &str,
        nama: &str,
        harga_beli: i64,
        harga_jual: i64,
        stok: i32,
    ) -> i64 {
        let (prod_id,): (i32,) = sqlx::query_as(
            "INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
             VALUES ($1, $2, $3, 'Umum', $4, $5, 'pcs')
             RETURNING id",
        )
        .bind(owner_id as i32)
        .bind(sku)
        .bind(nama)
        .bind(harga_beli)
        .bind(harga_jual)
        .fetch_one(&self.pool)
        .await
        .expect("Insert produk test harus berhasil");

        sqlx::query(
            "INSERT INTO inventories (unit_id, product_id, qty, reserved_qty, min_stock)
             VALUES ($1, $2, $3, 0, 2)",
        )
        .bind(unit_id as i32)
        .bind(prod_id)
        .bind(stok)
        .execute(&self.pool)
        .await
        .expect("Insert inventori test harus berhasil");

        prod_id as i64
    }

    async fn create_employee(
        &self,
        owner_id: i64,
        nama: &str,
        email: &str,
        password: &str,
        role: &str,
        assigned_units: &[i64],
    ) -> i64 {
        let pw_hash = bcrypt::hash(password, 4).unwrap();
        let (emp_id,): (i32,) = sqlx::query_as(
            "INSERT INTO users (owner_id, nama, email, password_hash, role, aktif)
             VALUES ($1, $2, $3, $4, $5, true)
             RETURNING id",
        )
        .bind(owner_id as i32)
        .bind(nama)
        .bind(email)
        .bind(pw_hash)
        .bind(role)
        .fetch_one(&self.pool)
        .await
        .expect("Insert karyawan test harus berhasil");

        for &uid in assigned_units {
            sqlx::query("INSERT INTO user_units (user_id, unit_id) VALUES ($1, $2)")
                .bind(emp_id)
                .bind(uid as i32)
                .execute(&self.pool)
                .await
                .expect("Penugasan user_units harus berhasil");
        }

        emp_id as i64
    }

    async fn get_stock(&self, unit_id: i64, product_id: i64) -> (i32, i32) {
        sqlx::query_as::<_, (i32, i32)>(
            "SELECT qty, reserved_qty FROM inventories WHERE unit_id = $1 AND product_id = $2",
        )
        .bind(unit_id as i32)
        .bind(product_id as i32)
        .fetch_optional(&self.pool)
        .await
        .expect("Query inventori harus berhasil")
        .unwrap_or((0, 0))
    }

    async fn teardown(self) {
        self.server_task.abort();
        self.pool.close().await;
        let _ = sqlx::query(&format!(
            "DROP DATABASE IF EXISTS \"{}\" WITH (FORCE)",
            self.db_name
        ))
        .execute(&self.admin_pool)
        .await;
        self.admin_pool.close().await;
        mark_test_finished();
    }
}

fn mark_test_finished() {
    if COMPLETED_TESTS.fetch_add(1, Ordering::SeqCst) + 1 >= TOTAL_SUITE_TESTS {
        if let Some(Ok(cluster)) = CLUSTER.get() {
            if let Some(name) = &cluster.ephemeral_container {
                let _ = Command::new("docker").args(["rm", "-f", name]).output();
            }
        }
    }
}

#[tokio::test]
async fn test_01_empty_db_migration_and_idempotency() {
    let Some(cluster) = acquire_cluster_or_skip("test_01_empty_db_migration_and_idempotency").await
    else {
        return;
    };
    if std::env::var("JWT_SECRET").is_err() {
        std::env::set_var("JWT_SECRET", TEST_JWT_SECRET);
    }

    let (db_name, admin_pool, pool) = TestHarness::setup_empty_db(cluster).await;

    // Pastikan DB benar-benar kosong di awal
    let before_tables: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = 'public'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(before_tables, 0);

    // 1. Jalankan schema_database.sql + AppState::new dari DB kosong
    let schema_sql = include_str!("../schema_database.sql");
    sqlx::raw_sql(schema_sql)
        .execute(&pool)
        .await
        .expect("Inisialisasi schema_database.sql pertama harus berhasil");
    let _state_first = AppState::new(pool.clone()).await;

    for required_table in [
        "users",
        "business_units",
        "user_units",
        "products",
        "inventories",
        "transactions",
        "transaction_items",
        "transaction_refunds",
        "transaction_refund_items",
        "cash_flows",
        "stock_movements",
        "audit_logs",
        "rental_service_orders",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM information_schema.tables
                WHERE table_schema = 'public' AND table_name = $1
            )",
        )
        .bind(required_table)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(exists, "Tabel inti '{required_table}' wajib tersedia");
    }

    let owners_after_first: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'owner'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(owners_after_first, 1);

    // 2. Uji idempotensi: jalankan ulang schema_database.sql + AppState::new pada DB yang sudah terisi
    sqlx::raw_sql(schema_sql)
        .execute(&pool)
        .await
        .expect("Eksekusi ulang schema_database.sql harus idempoten");
    let _state_second = AppState::new(pool.clone()).await;

    let owners_after_second: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM users WHERE role = 'owner'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        owners_after_second, 1,
        "Seed owner tidak boleh menggandakan data saat migrasi ulang"
    );

    pool.close().await;
    let _ = sqlx::query(&format!(
        "DROP DATABASE IF EXISTS \"{db_name}\" WITH (FORCE)"
    ))
    .execute(&admin_pool)
    .await;
    admin_pool.close().await;
    mark_test_finished();
}

#[tokio::test]
async fn test_02_transaksi_pagination_limit_cap_and_tenant_unit_isolation() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_02_transaksi_pagination_limit_cap_and_tenant_unit_isolation")
            .await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_a = h.create_owner("Owner A", "owner.a@test.local").await;
    let unit_a1 = h.create_unit(owner_a, "Cabang A1").await;
    let unit_a2 = h.create_unit(owner_a, "Cabang A2").await;
    let prod_a1 = h
        .create_product_with_stock(owner_a, unit_a1, "SKU-A1", "Kopi A1", 10_000, 20_000, 50)
        .await;
    let prod_a2 = h
        .create_product_with_stock(owner_a, unit_a2, "SKU-A2", "Teh A2", 8_000, 15_000, 50)
        .await;

    let owner_b = h.create_owner("Owner B", "owner.b@test.local").await;
    let unit_b1 = h.create_unit(owner_b, "Cabang B1").await;
    let prod_b1 = h
        .create_product_with_stock(owner_b, unit_b1, "SKU-B1", "Roti B1", 5_000, 12_000, 50)
        .await;

    let token_a = h.token_for("owner.a@test.local", owner_a, "owner", owner_a);
    let token_b = h.token_for("owner.b@test.local", owner_b, "owner", owner_b);

    // Isi data Owner A: 3 POS + 2 manual di Unit A1 (5), serta 1 POS + 1 manual di Unit A2 (2) => Total 7
    for idx in 1..=3 {
        let resp = h
            .client
            .post(format!("{}/api/pos/checkout", h.base_url))
            .bearer_auth(&token_a)
            .json(&json!({
                "unit_id": unit_a1,
                "items": [{ "produk_id": prod_a1, "jumlah": idx, "tipe": "barang" }],
                "metode_pembayaran": "Tunai"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }
    for amt in [55_000.0, 75_000.0] {
        let resp = h
            .client
            .post(format!("{}/api/transaksi", h.base_url))
            .bearer_auth(&token_a)
            .json(&json!({
                "unit_id": unit_a1,
                "jenis": "pengeluaran",
                "kategori": "Operasional",
                "jumlah": amt,
                "keterangan": "Biaya listrik"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }

    let resp_a2_pos = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&token_a)
        .json(&json!({
            "unit_id": unit_a2,
            "items": [{ "produk_id": prod_a2, "jumlah": 2, "tipe": "barang" }],
            "metode_pembayaran": "QRIS"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_a2_pos.status(), StatusCode::CREATED);

    let resp_a2_manual = h
        .client
        .post(format!("{}/api/transaksi", h.base_url))
        .bearer_auth(&token_a)
        .json(&json!({
            "unit_id": unit_a2,
            "jenis": "pemasukan",
            "kategori": "Modal Tambahan",
            "jumlah": 120_000.0,
            "keterangan": "Setoran"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_a2_manual.status(), StatusCode::CREATED);

    // Isi data Owner B: 2 POS + 1 manual di Unit B1 => Total 3
    for _ in 0..2 {
        let resp = h
            .client
            .post(format!("{}/api/pos/checkout", h.base_url))
            .bearer_auth(&token_b)
            .json(&json!({
                "unit_id": unit_b1,
                "items": [{ "produk_id": prod_b1, "jumlah": 1, "tipe": "barang" }],
                "metode_pembayaran": "Tunai"
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::CREATED);
    }
    let resp_b1_manual = h
        .client
        .post(format!("{}/api/transaksi", h.base_url))
        .bearer_auth(&token_b)
        .json(&json!({
            "unit_id": unit_b1,
            "jenis": "pengeluaran",
            "kategori": "Sewa",
            "jumlah": 90_000.0,
            "keterangan": "Sewa ruko"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp_b1_manual.status(), StatusCode::CREATED);

    // Halaman pertama (offset=0, limit=3)
    let page1: Value = h
        .client
        .get(format!("{}/api/transaksi?limit=3&offset=0", h.base_url))
        .bearer_auth(&token_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page1["data"]["total"], 7);
    assert_eq!(page1["data"]["limit"], 3);
    assert_eq!(page1["data"]["offset"], 0);
    let items1 = page1["data"]["items"].as_array().unwrap();
    assert_eq!(items1.len(), 3);

    // Halaman tengah (offset=3, limit=3)
    let page2: Value = h
        .client
        .get(format!("{}/api/transaksi?limit=3&offset=3", h.base_url))
        .bearer_auth(&token_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page2["data"]["total"], 7);
    assert_eq!(page2["data"]["offset"], 3);
    let items2 = page2["data"]["items"].as_array().unwrap();
    assert_eq!(items2.len(), 3);

    // Halaman terakhir (offset=6, limit=3)
    let page3: Value = h
        .client
        .get(format!("{}/api/transaksi?limit=3&offset=6", h.base_url))
        .bearer_auth(&token_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(page3["data"]["total"], 7);
    assert_eq!(page3["data"]["offset"], 6);
    let items3 = page3["data"]["items"].as_array().unwrap();
    assert_eq!(items3.len(), 1);

    // Pastikan tidak ada duplikasi antar-halaman dan tidak ada kebocoran milik Owner B
    let mut seen_signatures = std::collections::HashSet::new();
    for item in items1.iter().chain(items2.iter()).chain(items3.iter()) {
        assert_eq!(item["owner_id"].as_i64(), Some(owner_a));
        let sig = format!(
            "{}:{}:{}",
            item["kategori"].as_str().unwrap_or(""),
            item["id"].as_i64().unwrap_or(0),
            item["jumlah"].as_f64().unwrap_or(0.0)
        );
        assert!(
            seen_signatures.insert(sig),
            "Item halaman pagination tidak boleh tumpang tindih"
        );
    }
    assert_eq!(seen_signatures.len(), 7);

    // Pembatasan limit > 500
    let capped: Value = h
        .client
        .get(format!("{}/api/transaksi?limit=5000&offset=0", h.base_url))
        .bearer_auth(&token_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(capped["data"]["limit"], 500);

    // Isolasi lintas-unit pada tenant yang sama
    let unit_a1_only: Value = h
        .client
        .get(format!("{}/api/transaksi?unit_id={unit_a1}", h.base_url))
        .bearer_auth(&token_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(unit_a1_only["data"]["total"], 5);
    for item in unit_a1_only["data"]["items"].as_array().unwrap() {
        assert_eq!(item["unit_id"].as_i64(), Some(unit_a1));
    }

    // Isolasi lintas-tenant: Owner A ditolak mengakses unit milik Owner B
    let cross_tenant_resp = h
        .client
        .get(format!("{}/api/transaksi?unit_id={unit_b1}", h.base_url))
        .bearer_auth(&token_a)
        .send()
        .await
        .unwrap();
    assert_eq!(cross_tenant_resp.status(), StatusCode::FORBIDDEN);

    // Owner B hanya melihat 3 transaksi miliknya sendiri
    let tenant_b_list: Value = h
        .client
        .get(format!("{}/api/transaksi", h.base_url))
        .bearer_auth(&token_b)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(tenant_b_list["data"]["total"], 3);
    for item in tenant_b_list["data"]["items"].as_array().unwrap() {
        assert_eq!(item["owner_id"].as_i64(), Some(owner_b));
        assert_eq!(item["unit_id"].as_i64(), Some(unit_b1));
    }

    h.teardown().await;
}

#[tokio::test]
async fn test_03_employee_unassigned_unit_returns_403_forbidden() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_03_employee_unassigned_unit_returns_403_forbidden").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h.create_owner("Owner Cabang", "owner.emp@test.local").await;
    let assigned_unit = h.create_unit(owner_id, "Cabang Ditugaskan").await;
    let forbidden_unit = h.create_unit(owner_id, "Cabang Terlarang").await;

    let prod_assigned = h
        .create_product_with_stock(
            owner_id,
            assigned_unit,
            "SKU-ASG",
            "Item Cabang 1",
            5_000,
            10_000,
            20,
        )
        .await;
    let prod_forbidden = h
        .create_product_with_stock(
            owner_id,
            forbidden_unit,
            "SKU-FRB",
            "Item Cabang 2",
            5_000,
            10_000,
            20,
        )
        .await;

    let kasir_id = h
        .create_employee(
            owner_id,
            "Kasir Satu",
            "kasir1@test.local",
            "KasirAman123!",
            "kasir",
            &[assigned_unit],
        )
        .await;
    let kasir_token = h.token_for("kasir1@test.local", kasir_id, "kasir", owner_id);

    // Akses ke unit yang ditugaskan harus diizinkan
    let ok_shift = h
        .client
        .get(format!("{}/api/pos/shift/{assigned_unit}", h.base_url))
        .bearer_auth(&kasir_token)
        .send()
        .await
        .unwrap();
    assert_eq!(ok_shift.status(), StatusCode::OK);

    let ok_checkout = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({
            "unit_id": assigned_unit,
            "items": [{ "produk_id": prod_assigned, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok_checkout.status(), StatusCode::CREATED);

    // Akses ke unit yang TIDAK ditugaskan wajib 403 Forbidden di seluruh endpoint operasional
    let forbidden_trx = h
        .client
        .get(format!(
            "{}/api/transaksi?unit_id={forbidden_unit}",
            h.base_url
        ))
        .bearer_auth(&kasir_token)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_trx.status(), StatusCode::FORBIDDEN);

    let forbidden_shift = h
        .client
        .get(format!("{}/api/pos/shift/{forbidden_unit}", h.base_url))
        .bearer_auth(&kasir_token)
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_shift.status(), StatusCode::FORBIDDEN);

    let forbidden_checkout = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({
            "unit_id": forbidden_unit,
            "items": [{ "produk_id": prod_forbidden, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_checkout.status(), StatusCode::FORBIDDEN);

    let forbidden_req = h
        .client
        .post(format!("{}/api/gudang/permintaan", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({
            "unit_id": forbidden_unit,
            "nama_produk": "Item Cabang 2",
            "jumlah_diminta": 5,
            "alasan": "Coba akses ilegal"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_req.status(), StatusCode::FORBIDDEN);

    // Login karyawan dengan memilih unit yang tidak ditugaskan juga harus 403 Forbidden
    let forbidden_login = h
        .client
        .post(format!("{}/api/auth/karyawan/login", h.base_url))
        .json(&json!({
            "email": "kasir1@test.local",
            "password": "KasirAman123!",
            "unit_id_pilihan": forbidden_unit
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(forbidden_login.status(), StatusCode::FORBIDDEN);

    h.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_04_concurrent_checkout_when_stock_is_one() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_04_concurrent_checkout_when_stock_is_one").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h
        .create_owner("Owner Concurrency", "owner.race@test.local")
        .await;
    let unit_id = h.create_unit(owner_id, "Cabang Flash Sale").await;
    let product_id = h
        .create_product_with_stock(
            owner_id,
            unit_id,
            "LIMITED-1",
            "Barang Terbatas",
            50_000,
            100_000,
            1, // stok awal tepat 1!
        )
        .await;
    let token = h.token_for("owner.race@test.local", owner_id, "owner", owner_id);

    let workers = 8usize;
    let barrier = Arc::new(Barrier::new(workers));
    let mut handles = Vec::with_capacity(workers);

    for _ in 0..workers {
        let client = h.client.clone();
        let url = format!("{}/api/pos/checkout", h.base_url);
        let tok = token.clone();
        let bar = barrier.clone();
        handles.push(tokio::spawn(async move {
            bar.wait().await;
            client
                .post(url)
                .bearer_auth(tok)
                .json(&json!({
                    "unit_id": unit_id,
                    "items": [{ "produk_id": product_id, "jumlah": 1, "tipe": "barang" }],
                    "metode_pembayaran": "QRIS"
                }))
                .send()
                .await
                .expect("Request checkout paralel harus terkirim")
                .status()
        }));
    }

    let mut success_count = 0usize;
    let mut failed_count = 0usize;
    for handle in handles {
        let status = handle.await.unwrap();
        if status == StatusCode::CREATED {
            success_count += 1;
        } else {
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "Request kalah lock harus gagal terukur (400), bukan 500"
            );
            failed_count += 1;
        }
    }

    assert_eq!(success_count, 1, "Tepat 1 checkout yang boleh berhasil");
    assert_eq!(failed_count, workers - 1);

    let (qty_after, _) = h.get_stock(unit_id, product_id).await;
    assert_eq!(qty_after, 0, "Stok akhir wajib 0 dan tidak pernah negatif");

    let trx_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE unit_id = $1")
        .bind(unit_id as i32)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(trx_count, 1);

    h.teardown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_05_refund_partial_full_idempotent_parallel_and_item_types() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_05_refund_partial_full_idempotent_parallel_and_item_types")
            .await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h
        .create_owner("Owner Refund", "owner.refund@test.local")
        .await;
    let unit_id = h.create_unit(owner_id, "Cabang Hybrid").await;

    let prod_barang = h
        .create_product_with_stock(
            owner_id,
            unit_id,
            "BRG-01",
            "Kopi Bubuk",
            10_000,
            20_000,
            10,
        )
        .await;
    let prod_rental = h
        .create_product_with_stock(
            owner_id,
            unit_id,
            "RNT-01",
            "Kamera Sewa",
            500_000,
            50_000,
            5,
        )
        .await;
    let prod_jasa = h
        .create_product_with_stock(
            owner_id,
            unit_id,
            "JSA-01",
            "Cuci Sepatu",
            5_000,
            15_000,
            50,
        )
        .await;

    let token = h.token_for("owner.refund@test.local", owner_id, "owner", owner_id);

    // Checkout campuran: 3 barang (@20k=60k) + 1 rental (@50k=50k) + 2 jasa (@15k=30k) => total 140k
    let checkout_resp: Value = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_id": unit_id,
            "items": [
                { "produk_id": prod_barang, "jumlah": 3, "tipe": "barang" },
                { "produk_id": prod_rental, "jumlah": 1, "tipe": "rental", "durasi": 2, "unit_durasi": "jam" },
                { "produk_id": prod_jasa, "jumlah": 2, "tipe": "jasa" }
            ],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let trx_id = checkout_resp["data"]["id"].as_i64().unwrap();

    // Verifikasi stok pasca-checkout: barang 10->7, rental 5->4, jasa tetap 50
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 7);
    assert_eq!(h.get_stock(unit_id, prod_rental).await.0, 4);
    assert_eq!(h.get_stock(unit_id, prod_jasa).await.0, 50);

    // Ambil ID transaction_items
    let detail: Value = h
        .client
        .get(format!("{}/api/transaksi/{trx_id}", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let detail_items = detail["data"]["items"].as_array().unwrap();
    let item_barang_id = detail_items
        .iter()
        .find(|i| i["item_type"] == "barang")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let item_rental_id = detail_items
        .iter()
        .find(|i| i["item_type"] == "rental")
        .unwrap()["id"]
        .as_i64()
        .unwrap();
    let item_jasa_id = detail_items
        .iter()
        .find(|i| i["item_type"] == "jasa")
        .unwrap()["id"]
        .as_i64()
        .unwrap();

    // 1. Partial refund 1 unit barang + uji idempotency key yang sama
    let ref1_resp = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Kemasan penyok 1 pcs",
            "idempotency_key": "idem-barang-part-1",
            "void": false,
            "items": [{ "transaction_item_id": item_barang_id, "qty": 1 }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ref1_resp.status(), StatusCode::CREATED);
    let ref1_json: Value = ref1_resp.json().await.unwrap();
    let ref1_id = ref1_json["data"]["id"].as_i64().unwrap();
    assert_eq!(ref1_json["data"]["jumlah"].as_f64(), Some(20_000.0));
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 8);

    // Kirim ulang dengan idempotency_key yang sama persis -> idempoten, stok TIDAK bertambah dua kali
    let ref1_dup_resp = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Kemasan penyok 1 pcs",
            "idempotency_key": "idem-barang-part-1",
            "void": false,
            "items": [{ "transaction_item_id": item_barang_id, "qty": 1 }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ref1_dup_resp.status(), StatusCode::CREATED);
    let ref1_dup_json: Value = ref1_dup_resp.json().await.unwrap();
    assert_eq!(ref1_dup_json["data"]["id"].as_i64(), Some(ref1_id));
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 8);

    // 2. Refund item rental & jasa -> nominal kembali, namun stok fisik TIDAK bertambah via refund
    let ref_non_phys = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Batal layanan sewa & jasa",
            "idempotency_key": "idem-rental-jasa",
            "void": false,
            "items": [
                { "transaction_item_id": item_rental_id, "qty": 1 },
                { "transaction_item_id": item_jasa_id, "qty": 2 }
            ]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(ref_non_phys.status(), StatusCode::CREATED);
    assert_eq!(
        h.get_stock(unit_id, prod_rental).await.0,
        4,
        "Item rental tidak boleh menambah stok fisik lewat endpoint refund"
    );
    assert_eq!(
        h.get_stock(unit_id, prod_jasa).await.0,
        50,
        "Item jasa tidak boleh menambah stok fisik lewat endpoint refund"
    );

    // 3. Coba refund melebihi sisa qty barang (sisa 2, diminta 3) -> ditolak 400
    let over_qty_resp = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Melebihi sisa qty",
            "idempotency_key": "idem-over-qty",
            "void": false,
            "items": [{ "transaction_item_id": item_barang_id, "qty": 3 }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(over_qty_resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 8);

    // 4. Pelunasan refund penuh sisa transaksi (void sisa 2 barang = 40k)
    let full_rest_resp = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Refund sisa seluruhnya",
            "idempotency_key": "idem-final-full",
            "void": true,
            "items": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(full_rest_resp.status(), StatusCode::CREATED);
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 10);

    // Percobaan refund tambahan setelah lunas harus ditolak (409 Conflict)
    let after_full = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Double refund setelah lunas",
            "idempotency_key": "idem-after-full",
            "void": true,
            "items": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(after_full.status(), StatusCode::CONFLICT);
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 10);

    // 5. Parallel refund race pada transaksi baru (stok 10 -> 9 setelah checkout 1 pcs)
    let trx2_resp: Value = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_id": unit_id,
            "items": [{ "produk_id": prod_barang, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let trx2_id = trx2_resp["data"]["id"].as_i64().unwrap();
    assert_eq!(h.get_stock(unit_id, prod_barang).await.0, 9);

    let detail2: Value = h
        .client
        .get(format!("{}/api/transaksi/{trx2_id}", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let trx2_item_id = detail2["data"]["items"][0]["id"].as_i64().unwrap();

    let racers = 6usize;
    let barrier = Arc::new(Barrier::new(racers));
    let mut handles = Vec::with_capacity(racers);
    for idx in 0..racers {
        let client = h.client.clone();
        let url = format!("{}/api/transaksi/{trx2_id}/refund", h.base_url);
        let tok = token.clone();
        let bar = barrier.clone();
        handles.push(tokio::spawn(async move {
            bar.wait().await;
            client
                .post(url)
                .bearer_auth(tok)
                .json(&json!({
                    "alasan": "Balapan refund paralel",
                    "idempotency_key": format!("parallel-refund-{idx}"),
                    "void": false,
                    "items": [{ "transaction_item_id": trx2_item_id, "qty": 1 }]
                }))
                .send()
                .await
                .unwrap()
                .status()
        }));
    }

    let mut refund_ok = 0usize;
    let mut refund_rejected = 0usize;
    for handle in handles {
        let status = handle.await.unwrap();
        if status == StatusCode::CREATED {
            refund_ok += 1;
        } else {
            assert!(
                status == StatusCode::CONFLICT || status == StatusCode::BAD_REQUEST,
                "Refund paralel berlebih harus ditolak dengan 400/409, dapat: {status}"
            );
            refund_rejected += 1;
        }
    }
    assert_eq!(refund_ok, 1, "Hanya 1 refund paralel yang boleh berhasil");
    assert_eq!(refund_rejected, racers - 1);
    assert_eq!(
        h.get_stock(unit_id, prod_barang).await.0,
        10,
        "Stok barang hanya boleh kembali tepat 1 kali"
    );

    h.teardown().await;
}

#[tokio::test]
async fn test_06_stock_transfer_insufficient_stock_and_mid_flight_rollback() {
    let Some(cluster) = acquire_cluster_or_skip(
        "test_06_stock_transfer_insufficient_stock_and_mid_flight_rollback",
    )
    .await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h
        .create_owner("Owner Gudang", "owner.gudang@test.local")
        .await;
    let unit_asal = h.create_unit(owner_id, "Gudang Pusat").await;
    let unit_tujuan = h.create_unit(owner_id, "Cabang Tujuan").await;
    let prod_id = h
        .create_product_with_stock(
            owner_id,
            unit_asal,
            "TRF-01",
            "Beras 5kg",
            50_000,
            68_000,
            3,
        )
        .await;
    let token = h.token_for("owner.gudang@test.local", owner_id, "owner", owner_id);

    // 1. Pengajuan transfer melebihi stok tersedia (stok 3, minta 5) -> 409 Conflict
    let insufficient = h
        .client
        .post(format!("{}/api/gudang/transfer", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_asal_id": unit_asal,
            "unit_tujuan_id": unit_tujuan,
            "produk_id": prod_id,
            "jumlah": 5
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(insufficient.status(), StatusCode::CONFLICT);
    assert_eq!(h.get_stock(unit_asal, prod_id).await, (3, 0));

    // 2. Pengajuan transfer valid (jumlah = 3) -> status pending
    let created_resp = h
        .client
        .post(format!("{}/api/gudang/transfer", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_asal_id": unit_asal,
            "unit_tujuan_id": unit_tujuan,
            "produk_id": prod_id,
            "jumlah": 3
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created_resp.status(), StatusCode::CREATED);
    let created_json: Value = created_resp.json().await.unwrap();
    let transfer_id = created_json["data"]["id"].as_i64().unwrap();

    // Stok asal berkurang menjadi 2 sebelum persetujuan (misal terjual 1 di POS)
    let checkout_1 = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_id": unit_asal,
            "items": [{ "produk_id": prod_id, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(checkout_1.status(), StatusCode::CREATED);
    assert_eq!(h.get_stock(unit_asal, prod_id).await, (2, 0));

    // Persetujuan transfer 3 pcs saat stok sisa 2 pcs harus gagal & rollback tanpa mengubah reserved_qty
    let approve_fail = h
        .client
        .patch(format!(
            "{}/api/gudang/transfer/{transfer_id}/status",
            h.base_url
        ))
        .bearer_auth(&token)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve_fail.status(), StatusCode::CONFLICT);
    assert_eq!(h.get_stock(unit_asal, prod_id).await, (2, 0));
    let status_in_db: String =
        sqlx::query_scalar("SELECT status FROM stock_movements WHERE id = $1")
            .bind(transfer_id as i32)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(status_in_db, "pending");

    // 3. Simulasi kegagalan di tengah transaksi DB multi-langkah -> rollback atomik wajib menjaga konsistensi stok
    let mut tx = h.pool.begin().await.unwrap();
    sqlx::query("UPDATE inventories SET qty = qty - 2 WHERE unit_id = $1 AND product_id = $2")
        .bind(unit_asal as i32)
        .bind(prod_id as i32)
        .execute(&mut *tx)
        .await
        .unwrap();
    // Langkah berikutnya gagal karena melanggar CHECK (reserved_qty >= 0) / FK tidak valid
    let mid_flight_err = sqlx::query(
        "UPDATE inventories SET reserved_qty = -1 WHERE unit_id = $1 AND product_id = $2",
    )
    .bind(unit_asal as i32)
    .bind(prod_id as i32)
    .execute(&mut *tx)
    .await;
    assert!(mid_flight_err.is_err());
    tx.rollback().await.unwrap();

    // Stok asal & tujuan tetap utuh setelah rollback
    assert_eq!(h.get_stock(unit_asal, prod_id).await, (2, 0));
    assert_eq!(h.get_stock(unit_tujuan, prod_id).await, (0, 0));

    // 4. Tambah stok asal +2 (menjadi 4), lalu selesaikan alur transfer disetujui -> dikirim -> diterima
    sqlx::query("UPDATE inventories SET qty = 4 WHERE unit_id = $1 AND product_id = $2")
        .bind(unit_asal as i32)
        .bind(prod_id as i32)
        .execute(&h.pool)
        .await
        .unwrap();

    for next_st in ["disetujui", "dikirim", "diterima"] {
        let resp = h
            .client
            .patch(format!(
                "{}/api/gudang/transfer/{transfer_id}/status",
                h.base_url
            ))
            .bearer_auth(&token)
            .json(&json!({ "status": next_st }))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
    }
    assert_eq!(h.get_stock(unit_asal, prod_id).await, (1, 0));
    assert_eq!(h.get_stock(unit_tujuan, prod_id).await, (3, 0));

    h.teardown().await;
}

#[tokio::test]
async fn test_07_observability_request_id_ready_and_metrics() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_07_observability_request_id_ready_and_metrics").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    // 1. x-request-id masuk dikembalikan utuh di response header
    let echo_resp = h
        .client
        .get(format!("{}/health", h.base_url))
        .header("x-request-id", "trace-korelasi-001")
        .send()
        .await
        .unwrap();
    assert_eq!(echo_resp.status(), StatusCode::OK);
    assert_eq!(
        echo_resp
            .headers()
            .get("x-request-id")
            .and_then(|v| v.to_str().ok()),
        Some("trace-korelasi-001")
    );

    // 2. Tanpa x-request-id -> digenerate otomatis
    let gen_resp = h
        .client
        .get(format!("{}/ready", h.base_url))
        .send()
        .await
        .unwrap();
    assert_eq!(gen_resp.status(), StatusCode::OK);
    let generated_id = gen_resp
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    assert!(generated_id.starts_with("req-"));
    assert_eq!(gen_resp.text().await.unwrap(), "ready");

    // 3. Picu kegagalan login & ambil /metrics berformat Prometheus
    let failed_login = h
        .client
        .post(format!("{}/api/auth/owner/login", h.base_url))
        .json(&json!({
            "email": "tidakada@test.local",
            "password": "salah"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(failed_login.status(), StatusCode::UNAUTHORIZED);

    let metrics_resp = h
        .client
        .get(format!("{}/metrics", h.base_url))
        .send()
        .await
        .unwrap();
    assert_eq!(metrics_resp.status(), StatusCode::OK);
    let metrics_text = metrics_resp.text().await.unwrap();
    assert!(metrics_text.contains("ippl_http_requests_total "));
    assert!(metrics_text.contains("ippl_http_request_duration_seconds_bucket"));
    assert!(metrics_text.contains("ippl_auth_login_failures_total 1"));

    // 4. Jika salah satu tabel inti hilang, /ready harus mengembalikan 503 Service Unavailable
    sqlx::query("DROP TABLE audit_logs CASCADE")
        .execute(&h.pool)
        .await
        .unwrap();
    let degraded_ready = h
        .client
        .get(format!("{}/ready", h.base_url))
        .send()
        .await
        .unwrap();
    assert_eq!(degraded_ready.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(degraded_ready.text().await.unwrap(), "not ready");

    h.teardown().await;
}

#[tokio::test]
async fn test_08_ai_fallback_chat_history_anomaly_resolve_and_forecast() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_08_ai_fallback_chat_history_anomaly_resolve_and_forecast")
            .await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h.create_owner("Owner AI", "owner.ai@test.local").await;
    let unit_id = h.create_unit(owner_id, "Cabang AI").await;
    let _prod = h
        .create_product_with_stock(owner_id, unit_id, "AI-1", "Item Kritis", 5_000, 9_000, 1)
        .await;
    let other_owner = h.create_owner("Owner Lain", "owner.lain@test.local").await;
    let token = h.token_for("owner.ai@test.local", owner_id, "owner", owner_id);
    let other_token = h.token_for("owner.lain@test.local", other_owner, "owner", other_owner);

    // Chat: sesi baru dibuat & disimpan; conversation_id dikirim sebagai string (seperti Flutter)
    let chat1: Value = h
        .client
        .post(format!("{}/api/ai/chat", h.base_url))
        .bearer_auth(&token)
        .json(&json!({ "message": "cek stok kritis" }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(chat1["status"], "success");
    let cid = chat1["data"]["conversation_id"].as_i64().unwrap();
    assert!(chat1["data"]["reply"]
        .as_str()
        .unwrap()
        .contains("Item Kritis"));

    let chat2 = h
        .client
        .post(format!("{}/api/ai/chat", h.base_url))
        .bearer_auth(&token)
        .json(&json!({ "message": "omzet?", "conversation_id": cid.to_string() }))
        .send()
        .await
        .unwrap();
    assert_eq!(chat2.status(), StatusCode::OK);

    let msgs: Value = h
        .client
        .get(format!(
            "{}/api/ai/conversations/{cid}/messages",
            h.base_url
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(msgs["messages"].as_array().unwrap().len(), 4);

    // Isolasi tenant: owner lain tidak boleh membaca percakapan ini
    let foreign = h
        .client
        .get(format!(
            "{}/api/ai/conversations/{cid}/messages",
            h.base_url
        ))
        .bearer_auth(&other_token)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::NOT_FOUND);

    // Anomali: stok kritis terdeteksi, bisa ditandai selesai & persisten
    let an: Value = h
        .client
        .get(format!("{}/api/ai/anomali", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let first = &an["data"].as_array().unwrap()[0];
    let key = first["anomaly_key"].as_str().unwrap().to_string();
    assert_eq!(first["is_diselesaikan"], false);

    let resolved = h
        .client
        .post(format!("{}/api/ai/anomali/resolve", h.base_url))
        .bearer_auth(&token)
        .json(&json!({ "anomaly_key": key, "resolved": true }))
        .send()
        .await
        .unwrap();
    assert_eq!(resolved.status(), StatusCode::OK);

    let an2: Value = h
        .client
        .get(format!("{}/api/ai/anomali", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(an2["data"][0]["is_diselesaikan"], true);

    // Forecast mengikuti kontrak Flutter (`proyeksi`) dan horizon
    let fc: Value = h
        .client
        .get(format!(
            "{}/api/ai/forecast/{unit_id}?horizon=30",
            h.base_url
        ))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(fc["data"]["proyeksi"].as_array().unwrap().len(), 30);

    let pf = h
        .client
        .get(format!("{}/api/ai/forecast/{unit_id}/products", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(pf.status(), StatusCode::OK);

    for path in ["reallocation", "portfolio"] {
        let r = h
            .client
            .get(format!("{}/api/ai/{path}", h.base_url))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::OK, "endpoint {path}");
    }

    h.teardown().await;
}

#[tokio::test]
async fn test_09_stok_opname_persists_and_lists() {
    let Some(cluster) = acquire_cluster_or_skip("test_09_stok_opname_persists_and_lists").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h
        .create_owner("Owner Opname", "owner.opname@test.local")
        .await;
    let unit = h.create_unit(owner_id, "Gudang Opname").await;
    let prod_id = h
        .create_product_with_stock(owner_id, unit, "OPN-01", "Gula 1kg", 10_000, 14_000, 10)
        .await;
    let token = h.token_for("owner.opname@test.local", owner_id, "owner", owner_id);

    let created = h
        .client
        .post(format!("{}/api/gudang/opname", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_id": unit,
            "product_id": prod_id,
            "stok_fisik": 7,
            "alasan": "Barang rusak"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    assert_eq!(h.get_stock(unit, prod_id).await, (7, 0));

    let listed: Value = h
        .client
        .get(format!("{}/api/gudang/opname", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = listed["data"].as_array().expect("data array");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["selisih"], -3);
    assert_eq!(items[0]["product_id"], prod_id);

    h.teardown().await;
}

#[tokio::test]
async fn test_10_update_produk_unit_scoped_me_and_zero_total_checkout() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_10_update_produk_unit_scoped_me_and_zero_total_checkout")
            .await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h
        .create_owner("Owner Audit", "owner.audit@test.local")
        .await;
    let unit_a = h.create_unit(owner_id, "Unit A").await;
    let unit_b = h.create_unit(owner_id, "Unit B").await;
    let prod_id = h
        .create_product_with_stock(owner_id, unit_a, "AUD-01", "Tisu", 5_000, 8_000, 10)
        .await;
    // Produk yang sama juga ada di unit B (mensimulasikan stok tersebar).
    sqlx::query("INSERT INTO inventories (unit_id, product_id, qty, reserved_qty, min_stock) VALUES ($1, $2, 7, 0, 2)")
        .bind(unit_b as i32)
        .bind(prod_id as i32)
        .execute(&h.pool)
        .await
        .unwrap();

    let token = h.token_for("owner.audit@test.local", owner_id, "owner", owner_id);

    // Tanpa unit_id dan produk ada di >1 unit -> 409.
    let ambiguous = h
        .client
        .put(format!("{}/api/produk/{prod_id}", h.base_url))
        .bearer_auth(&token)
        .json(&json!({ "stok": 15 }))
        .send()
        .await
        .unwrap();
    assert_eq!(ambiguous.status(), StatusCode::CONFLICT);

    // Dengan unit_id, hanya unit A yang berubah.
    let scoped = h
        .client
        .put(format!("{}/api/produk/{prod_id}", h.base_url))
        .bearer_auth(&token)
        .json(&json!({ "stok": 15, "unit_id": unit_a }))
        .send()
        .await
        .unwrap();
    assert_eq!(scoped.status(), StatusCode::OK);
    assert_eq!(h.get_stock(unit_a, prod_id).await, (15, 0));
    assert_eq!(h.get_stock(unit_b, prod_id).await, (7, 0));

    // /auth/me valid -> 200
    let me = h
        .client
        .get(format!("{}/api/auth/me", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(me.status(), StatusCode::OK);
    let me_json: Value = me.json().await.unwrap();
    assert_eq!(me_json["data"]["email"], "owner.audit@test.local");
    assert_eq!(me_json["data"]["peran"], "owner");

    // /auth/me untuk akun nonaktif -> 401
    sqlx::query("UPDATE users SET aktif = false WHERE id = $1")
        .bind(owner_id as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let me_disabled = h
        .client
        .get(format!("{}/api/auth/me", h.base_url))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(me_disabled.status(), StatusCode::UNAUTHORIZED);

    h.teardown().await;
}

#[tokio::test]
async fn test_11_zero_total_checkout_rejected() {
    let Some(cluster) = acquire_cluster_or_skip("test_11_zero_total_checkout_rejected").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h.create_owner("Owner Zero", "owner.zero@test.local").await;
    let unit = h.create_unit(owner_id, "Unit Zero").await;
    let prod = h
        .create_product_with_stock(owner_id, unit, "ZRO-01", "Barang Gratis", 1_000, 10_000, 5)
        .await;
    let token = h.token_for("owner.zero@test.local", owner_id, "owner", owner_id);

    // Diskon item membuat total 0 -> ditolak 400.
    let resp = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_id": unit,
            "items": [ { "produk_id": prod, "jumlah": 1, "tipe": "barang", "harga_satuan": 0.0 } ],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    assert_eq!(h.get_stock(unit, prod).await, (5, 0));

    h.teardown().await;
}

#[tokio::test]
async fn test_12_void_with_transaction_discount_items_sum_to_header() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_12_void_with_transaction_discount_items_sum_to_header").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h.create_owner("Owner Void", "owner.void@test.local").await;
    let unit = h.create_unit(owner_id, "Unit Void").await;
    let p1 = h
        .create_product_with_stock(owner_id, unit, "VOD-01", "Barang A", 5_000, 10_000, 10)
        .await;
    let p2 = h
        .create_product_with_stock(owner_id, unit, "VOD-02", "Barang B", 7_000, 15_000, 10)
        .await;
    let token = h.token_for("owner.void@test.local", owner_id, "owner", owner_id);

    // 1x10.000 + 3x15.000 = 55.000, diskon transaksi 7.777 -> total 47.223
    let checkout: Value = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "unit_id": unit,
            "items": [
                { "produk_id": p1, "jumlah": 1, "tipe": "barang" },
                { "produk_id": p2, "jumlah": 3, "tipe": "barang" }
            ],
            "diskon_nominal": 7777.0,
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let trx_id = checkout["data"]["id"].as_i64().expect("checkout sukses");

    let void = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&token)
        .json(&json!({
            "alasan": "Batal total",
            "idempotency_key": "void-diskon-1",
            "void": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(void.status(), StatusCode::CREATED);

    let (header, items_sum): (rust_decimal::Decimal, rust_decimal::Decimal) = sqlx::query_as(
        "SELECT r.jumlah, COALESCE((SELECT SUM(ri.jumlah) FROM transaction_refund_items ri WHERE ri.refund_id = r.id), 0)
         FROM transaction_refunds r WHERE r.transaction_id = $1",
    )
    .bind(trx_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(header, items_sum);
    assert_eq!(h.get_stock(unit, p1).await.0, 10);
    assert_eq!(h.get_stock(unit, p2).await.0, 10);

    h.teardown().await;
}

#[tokio::test]
async fn test_13_qris_gobiz_per_unit_unique_code_and_atomic_checkout() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_13_qris_gobiz_per_unit_unique_code_and_atomic_checkout")
            .await
    else {
        return;
    };
    std::env::set_var("GOBIZ_MOCK_MODE", "true");
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h.create_owner("Owner QRIS", "owner.qris@test.local").await;
    let unit = h.create_unit(owner_id, "Kafe QRIS").await;
    let prod = h
        .create_product_with_stock(owner_id, unit, "QRS-01", "Es Kopi Susu", 8_000, 20_000, 10)
        .await;
    let owner_token = h.token_for("owner.qris@test.local", owner_id, "owner", owner_id);

    // Buat akun kasir untuk menguji RBAC (kasir tidak boleh mengubah konfigurasi QRIS Owner)
    let kasir_id: i32 = sqlx::query_scalar(
        "INSERT INTO users (owner_id, nama, email, password_hash, role, aktif)
         VALUES ($1, 'Kasir QRIS', 'kasir.qris@test.local', 'hash', 'kasir', true)
         RETURNING id",
    )
    .bind(owner_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_units (user_id, unit_id) VALUES ($1, $2)")
        .bind(kasir_id)
        .bind(unit as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let kasir_token = h.token_for("kasir.qris@test.local", kasir_id as i64, "kasir", owner_id);

    // String QRIS statis valid dengan CRC16-CCITT yang benar
    let qris_body = "00020101021126610014COM.GO-JEK.WWW01189360091431234567890210G1234567890303UMI51440014ID.CO.QRIS.WWW0215ID10200123456780303UMI5204581253033605802ID5909KAFE QRIS6007JAKARTA6105123456304";
    let static_qris = format!(
        "{}{}",
        qris_body,
        core_backend::qris_emv::crc16_ccitt(qris_body.as_bytes())
    );

    // 1. Kasir ditolak saat mencoba mengubah konfigurasi QRIS unit
    let kasir_put = h
        .client
        .put(format!("{}/api/usaha/{unit}/qris-config", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({
            "qris_static_string": static_qris,
            "gobiz_phone": "08123456789"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(kasir_put.status(), StatusCode::FORBIDDEN);

    // 2. Owner menyimpan konfigurasi QRIS statis & nomor HP GoBiz
    let owner_put = h
        .client
        .put(format!("{}/api/usaha/{unit}/qris-config", h.base_url))
        .bearer_auth(&owner_token)
        .json(&json!({
            "qris_static_string": static_qris,
            "gobiz_phone": "08123456789",
            "poll_interval_secs": 6
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(owner_put.status(), StatusCode::OK);
    let cfg_json: Value = owner_put.json().await.unwrap();
    assert_eq!(cfg_json["data"]["qris_configured"], true);

    // 3. Owner melakukan alur login OTP GoBiz (mock mode)
    let otp_req = h
        .client
        .post(format!(
            "{}/api/usaha/{unit}/qris-config/request-otp",
            h.base_url
        ))
        .bearer_auth(&owner_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(otp_req.status(), StatusCode::OK);

    let otp_verify = h
        .client
        .post(format!(
            "{}/api/usaha/{unit}/qris-config/verify-otp",
            h.base_url
        ))
        .bearer_auth(&owner_token)
        .json(&json!({ "otp_code": "1234" }))
        .send()
        .await
        .unwrap();
    assert_eq!(otp_verify.status(), StatusCode::OK);
    let verified_json: Value = otp_verify.json().await.unwrap();
    assert_eq!(verified_json["data"]["auth_status"], "connected");
    assert_eq!(verified_json["data"]["gobiz_merchant_id"], "M-MOCK-001");

    // 4. Kasir membuka shift
    let buka_shift = h
        .client
        .post(format!("{}/api/pos/shift/buka", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({ "unit_id": unit, "modal_awal": 100000.0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(buka_shift.status(), StatusCode::CREATED);

    // 5. Buat 2 tagihan QRIS bersamaan dengan nominal keranjang identik (Rp 40.000)
    let create_payload = json!({
        "unit_id": unit,
        "items": [{ "produk_id": prod, "jumlah": 2, "tipe": "barang" }],
        "notes": "Meja 3"
    });

    let q1_resp = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&create_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(q1_resp.status(), StatusCode::CREATED);
    let q1: Value = q1_resp.json().await.unwrap();

    let q2_resp = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&create_payload)
        .send()
        .await
        .unwrap();
    assert_eq!(q2_resp.status(), StatusCode::CREATED);
    let q2: Value = q2_resp.json().await.unwrap();

    let code1 = q1["data"]["payment_code"].as_str().unwrap().to_string();
    let code2 = q2["data"]["payment_code"].as_str().unwrap().to_string();
    let uc1 = q1["data"]["unique_code"].as_i64().unwrap();
    let uc2 = q2["data"]["unique_code"].as_i64().unwrap();
    assert!((1..=99).contains(&uc1));
    assert!((1..=99).contains(&uc2));
    assert_ne!(uc1, uc2, "kode unik untuk 2 tagihan pending dengan nominal sama harus berbeda");
    assert!(q1["data"]["qris_payload"]
        .as_str()
        .unwrap()
        .starts_with("000201010212"));
    assert_eq!(q1["data"]["auto_verify_enabled"], true);

    // Stok belum boleh berkurang sebelum dibayar!
    assert_eq!(h.get_stock(unit, prod).await.0, 10);

    // 6. Batalkan tagihan #2 -> tidak memotong stok dan tidak bisa dibayar lagi
    let cancel2 = h
        .client
        .post(format!("{}/api/pos/qris/{code2}/cancel", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(cancel2.status(), StatusCode::OK);

    let pay_cancelled = h
        .client
        .post(format!("{}/api/pos/qris/{code2}/confirm-manual", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(pay_cancelled.status(), StatusCode::CONFLICT);

    // 7. Selesaikan tagihan #1 via mock-pay -> atomik potong stok + update shift non-tunai
    let pay1 = h
        .client
        .post(format!("{}/api/pos/qris/{code1}/mock-pay", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(pay1.status(), StatusCode::OK);
    let paid1: Value = pay1.json().await.unwrap();
    assert_eq!(paid1["data"]["status"], "paid");
    let trx_id = paid1["data"]["trx_id"].as_i64().expect("trx_id wajib terisi");
    assert_eq!(h.get_stock(unit, prod).await.0, 8);

    // 8. Panggil mock-pay kedua kalinya -> idempoten (tidak membuat transaksi/potong stok ulang)
    let pay1_again = h
        .client
        .post(format!("{}/api/pos/qris/{code1}/mock-pay", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(pay1_again.status(), StatusCode::OK);
    let paid1_again: Value = pay1_again.json().await.unwrap();
    assert_eq!(paid1_again["data"]["trx_id"].as_i64(), Some(trx_id));
    assert_eq!(h.get_stock(unit, prod).await.0, 8);

    // 9. Pastikan shift kasir mencatat total non-tunai = base_amount (40.000)
    let non_tunai: rust_decimal::Decimal = sqlx::query_scalar(
        "SELECT total_penjualan_non_tunai FROM cashier_shifts WHERE unit_id = $1 AND status = 'open'",
    )
    .bind(unit as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(non_tunai, rust_decimal::Decimal::from(40_000));

    h.teardown().await;
}
