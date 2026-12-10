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
const TOTAL_SUITE_TESTS: usize = 20;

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

    // Kasir wajib membuka shift terlebih dahulu sebelum checkout (HIGH-01)
    let no_shift_checkout = h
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
    assert_eq!(no_shift_checkout.status(), StatusCode::BAD_REQUEST);

    let buka_shift_res = h
        .client
        .post(format!("{}/api/pos/shift/buka", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({
            "unit_id": assigned_unit,
            "modal_awal": 50000.0
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(buka_shift_res.status(), StatusCode::CREATED);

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
    sqlx::query("UPDATE products SET kategori = 'rental' WHERE id = $1")
        .bind(prod_rental as i32)
        .execute(&h.pool)
        .await
        .unwrap();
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
    sqlx::query("UPDATE products SET kategori = 'jasa' WHERE id = $1")
        .bind(prod_jasa as i32)
        .execute(&h.pool)
        .await
        .unwrap();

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
            "items": [ { "produk_id": prod, "jumlah": 1, "tipe": "barang", "diskon": 10_000.0 } ],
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

    // Kasir dilarang melakukan konfirmasi manual override (hanya owner/manager)
    let kasir_manual = h
        .client
        .post(format!("{}/api/pos/qris/{code2}/confirm-manual", h.base_url))
        .bearer_auth(&kasir_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(kasir_manual.status(), StatusCode::FORBIDDEN);

    let pay_cancelled = h
        .client
        .post(format!("{}/api/pos/qris/{code2}/confirm-manual", h.base_url))
        .bearer_auth(&owner_token)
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

#[tokio::test]
async fn test_14_critical_security_and_stock_integrity() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_14_critical_security_and_stock_integrity").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner = h.create_owner("Owner Crit", "owner.crit@test.local").await;
    let u1 = h.create_unit(owner, "Toko Utama").await;
    let u2 = h.create_unit(owner, "Gudang Cabang").await;
    let prod = h
        .create_product_with_stock(owner, u1, "CRT-01", "Kopi Arabika", 10_000, 50_000, 10)
        .await;
    let kasir = h
        .create_employee(
            owner,
            "Kasir Crit",
            "kasir.crit@test.local",
            "PasswordKuat123!",
            "kasir",
            &[u1],
        )
        .await;
    let auditor = h
        .create_employee(
            owner,
            "Auditor Crit",
            "auditor.crit@test.local",
            "PasswordKuat123!",
            "auditor",
            &[u1],
        )
        .await;
    let t_owner = h.token_for("owner.crit@test.local", owner, "owner", owner);
    let t_kasir = h.token_for("kasir.crit@test.local", kasir, "kasir", owner);
    let t_auditor = h.token_for("auditor.crit@test.local", auditor, "auditor", owner);

    // 1. Critical #1: Upgrade tier gratis tanpa X-Billing-Token ditolak (402 Payment Required)
    let free_upgrade = h
        .client
        .post(format!("{}/api/auth/owner/upgrade-tier", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "paket_baru": "enterprise" }))
        .send()
        .await
        .unwrap();
    assert_eq!(free_upgrade.status(), StatusCode::PAYMENT_REQUIRED);

    // 2. Critical #5: GET /api/karyawan wajib mengembalikan unit_akses_ids tidak kosong
    let emps: Value = h
        .client
        .get(format!("{}/api/karyawan", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let kasir_row = emps["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["email"] == "kasir.crit@test.local")
        .expect("karyawan kasir wajib ditemukan");
    assert_eq!(kasir_row["unit_akses_ids"], json!([u1]));

    // 3. Critical #2: Auditor dilarang checkout POS (403)
    let aud_checkout = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_auditor)
        .json(&json!({
            "unit_id": u1,
            "items": [{ "produk_id": prod, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(aud_checkout.status(), StatusCode::FORBIDDEN);

    // 4. Critical #3: Buka shift kasir dulu (HIGH-01), lalu keranjang duplikat item melebihi stok (8 + 8 > 10) ditolak (400)
    let shift_crit = h
        .client
        .post(format!("{}/api/pos/shift/buka", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({ "unit_id": u1, "modal_awal": 50_000.0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(shift_crit.status(), StatusCode::CREATED);

    let dup_checkout = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({
            "unit_id": u1,
            "items": [
                { "produk_id": prod, "jumlah": 8, "tipe": "barang" },
                { "produk_id": prod, "jumlah": 8, "tipe": "barang" }
            ],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(dup_checkout.status(), StatusCode::BAD_REQUEST);
    assert_eq!(h.get_stock(u1, prod).await, (10, 0));

    // 5. Critical #2: Manipulasi harga_satuan katalog (1.0 vs DB 50.000) diabaikan -> tetap 50.000
    let tamper_resp = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({
            "unit_id": u1,
            "items": [{ "produk_id": prod, "jumlah": 1, "tipe": "barang", "harga_satuan": 1.0 }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(tamper_resp.status(), StatusCode::CREATED);
    let tamper_body: Value = tamper_resp.json().await.unwrap();
    assert_eq!(tamper_body["data"]["jumlah"].as_f64(), Some(50_000.0));
    assert_eq!(h.get_stock(u1, prod).await, (9, 0));

    // 6. Critical #3: Reserved qty transfer (6 dari 9 -> bebas 3) dihormati oleh POS & Opname
    let tr_resp: Value = h
        .client
        .post(format!("{}/api/gudang/transfer", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_asal_id": u1,
            "unit_tujuan_id": u2,
            "produk_id": prod,
            "jumlah": 6
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tr_id = tr_resp["data"]["id"].as_i64().expect("transfer id");
    let approve = h
        .client
        .patch(format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve.status(), StatusCode::OK);
    assert_eq!(h.get_stock(u1, prod).await, (9, 6));

    // Checkout 4 unit (> 3 bebas) ditolak 400
    let over_reserved = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({
            "unit_id": u1,
            "items": [{ "produk_id": prod, "jumlah": 4, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(over_reserved.status(), StatusCode::BAD_REQUEST);

    // Stok opname < reserved_qty (4 < 6) ditolak 409 Conflict
    let bad_opname = h
        .client
        .post(format!("{}/api/gudang/opname", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": u1,
            "product_id": prod,
            "stok_fisik": 4,
            "alasan": "Tes di bawah reservasi"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_opname.status(), StatusCode::CONFLICT);
    assert_eq!(h.get_stock(u1, prod).await, (9, 6));

    // 7. Critical #6: Endpoint AI tak terdaftar (/api/ai/docs) ditolak 404,
    //    dan path traversal mentah over-the-wire (/api/ai/%2e%2e/openapi.json) ditolak 400
    let unlisted_ai = h
        .client
        .get(format!("{}/api/ai/docs", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap();
    assert_eq!(unlisted_ai.status(), StatusCode::NOT_FOUND);

    {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let addr = h.base_url.trim_start_matches("http://");
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        let raw_req = format!(
            "GET /api/ai/%2e%2e/openapi.json HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(raw_req.as_bytes()).await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        let response_text = String::from_utf8_lossy(&buf);
        assert!(
            response_text.starts_with("HTTP/1.1 400 "),
            "expected 400 Bad Request, got: {}",
            response_text.lines().next().unwrap_or("")
        );
    }

    h.teardown().await;
}

#[tokio::test]
async fn test_15_phase2a_rbac_auth_lock_and_shift_concurrency() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_15_phase2a_rbac_auth_lock_and_shift_concurrency").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner = h.create_owner("Owner P2A", "owner.p2a@test.local").await;
    let u1 = h.create_unit(owner, "Cabang Satu").await;
    let u2 = h.create_unit(owner, "Cabang Dua").await;
    let prod_u1 = h
        .create_product_with_stock(owner, u1, "P2A-1", "Produk Cabang 1", 5_000, 15_000, 20)
        .await;
    let prod_u2 = h
        .create_product_with_stock(owner, u2, "P2A-2", "Produk Cabang 2", 5_000, 15_000, 20)
        .await;

    let mgr_u1 = h
        .create_employee(
            owner,
            "Manager U1",
            "mgr.u1@test.local",
            "PasswordKuat123!",
            "manager",
            &[u1],
        )
        .await;
    let kasir_u2 = h
        .create_employee(
            owner,
            "Kasir U2",
            "kasir.u2@test.local",
            "PasswordKuat123!",
            "kasir",
            &[u2],
        )
        .await;
    let auditor_u1 = h
        .create_employee(
            owner,
            "Auditor U1",
            "aud.u1@test.local",
            "PasswordKuat123!",
            "auditor",
            &[u1],
        )
        .await;

    let t_owner = h.token_for("owner.p2a@test.local", owner, "owner", owner);
    let t_mgr1 = h.token_for("mgr.u1@test.local", mgr_u1, "manager", owner);
    let t_kasir2 = h.token_for("kasir.u2@test.local", kasir_u2, "kasir", owner);
    let t_aud1 = h.token_for("aud.u1@test.local", auditor_u1, "auditor", owner);

    // 1. High #15: 5 panggilan buka shift paralel -> tepat 1 sukses, 1 shift 'open' di DB
    let mut shift_tasks = Vec::new();
    for _ in 0..5 {
        let client = h.client.clone();
        let url = format!("{}/api/pos/shift/buka", h.base_url);
        let tok = t_owner.clone();
        shift_tasks.push(tokio::spawn(async move {
            client
                .post(url)
                .bearer_auth(tok)
                .json(&json!({ "unit_id": u1, "modal_awal": 100_000.0 }))
                .send()
                .await
                .unwrap()
                .status()
        }));
    }
    let mut open_ok = 0usize;
    for task in shift_tasks {
        if task.await.unwrap().is_success() {
            open_ok += 1;
        }
    }
    assert_eq!(open_ok, 1, "hanya 1 shift open yang boleh terbentuk paralel");
    let open_count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM cashier_shifts WHERE unit_id = $1 AND status = 'open'",
    )
    .bind(u1 as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(open_count, 1);

    // 2. High #9: 12 request paralel PATCH transfer status tidak memicu SQLx pool deadlock
    let tr_body: Value = h
        .client
        .post(format!("{}/api/gudang/transfer", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_asal_id": u1,
            "unit_tujuan_id": u2,
            "produk_id": prod_u1,
            "jumlah": 5
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let tr_id = tr_body["data"]["id"].as_i64().expect("transfer id");
    let mut tr_tasks = Vec::new();
    for _ in 0..12 {
        let client = h.client.clone();
        let url = format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url);
        let tok = t_owner.clone();
        tr_tasks.push(tokio::spawn(async move {
            client
                .patch(url)
                .bearer_auth(tok)
                .json(&json!({ "status": "disetujui" }))
                .send()
                .await
                .unwrap()
                .status()
        }));
    }
    let mut approved_ok = 0usize;
    for task in tr_tasks {
        let st = task.await.unwrap();
        if st == StatusCode::OK {
            approved_ok += 1;
        } else {
            assert_eq!(st, StatusCode::CONFLICT);
        }
    }
    assert_eq!(approved_ok, 1);

    // 3. High #11: RBAC lintas modul
    assert_eq!(
        h.client
            .get(format!("{}/api/audit-logs", h.base_url))
            .bearer_auth(&t_kasir2)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .post(format!("{}/api/ai/chat", h.base_url))
            .bearer_auth(&t_kasir2)
            .json(&json!({ "message": "Lihat omzet seluruh cabang" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .get(format!("{}/api/ai/conversations", h.base_url))
            .bearer_auth(&t_kasir2)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .get(format!("{}/api/ai/reallocation", h.base_url))
            .bearer_auth(&t_kasir2)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .post(format!("{}/api/gudang/permintaan", h.base_url))
            .bearer_auth(&t_aud1)
            .json(&json!({
                "unit_id": u1,
                "nama_produk": "Kopi",
                "jumlah_diminta": 5,
                "alasan": "Test"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .post(format!("{}/api/pos/rental/return", h.base_url))
            .bearer_auth(&t_aud1)
            .json(&json!({ "order_id": 1 }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .post(format!("{}/api/gudang/permintaan", h.base_url))
            .bearer_auth(&t_owner)
            .json(&json!({
                "unit_id": u1,
                "nama_produk": "Kopi",
                "jumlah_diminta": 0,
                "alasan": "Invalid"
            }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        h.client
            .put(format!("{}/api/karyawan/{kasir_u2}", h.base_url))
            .bearer_auth(&t_mgr1)
            .json(&json!({ "nama": "Hack" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .delete(format!("{}/api/karyawan/{kasir_u2}", h.base_url))
            .bearer_auth(&t_mgr1)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .delete(format!("{}/api/produk/{prod_u2}", h.base_url))
            .bearer_auth(&t_mgr1)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .delete(format!("{}/api/produk/{prod_u1}", h.base_url))
            .bearer_auth(&t_owner)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(
        h.client
            .delete(format!("{}/api/produk/999999", h.base_url))
            .bearer_auth(&t_owner)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );

    // 4. High #10: AI chat fallback 404 conversation_id TIDAK memotong kuota AI
    let quota_before: i32 = sqlx::query_scalar("SELECT sisa_kuota_ai FROM users WHERE id = $1")
        .bind(owner as i32)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    let bad_conv = h
        .client
        .post(format!("{}/api/ai/chat", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "message": "Halo", "conversation_id": 999999 }))
        .send()
        .await
        .unwrap();
    assert_eq!(bad_conv.status(), StatusCode::NOT_FOUND);
    let quota_after: i32 = sqlx::query_scalar("SELECT sisa_kuota_ai FROM users WHERE id = $1")
        .bind(owner as i32)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(quota_after, quota_before);

    // 5. High #12: Pending registration takeover protection, resend-otp password check, & atomic verify-2fa
    let victim_hash = bcrypt::hash("PasswordAsli123!", 4).unwrap();
    sqlx::query(
        "INSERT INTO users (nama, email, password_hash, role, aktif, nama_perusahaan, tier, kuota_unit_usaha, sisa_kuota_ai, is_2fa_active, otp_code, otp_expires_at)
         VALUES ('Korban Pending', 'pending.p2a@test.local', $1, 'owner', false, 'Usaha Korban', 'free', 2, 20, true, '654321', now() + interval '4 minutes')",
    )
    .bind(&victim_hash)
    .execute(&h.pool)
    .await
    .unwrap();

    // Penyerang mencoba daftar ulang dengan password berbeda saat OTP masih aktif -> hash & OTP korban tidak berubah
    let attacker_reg = h
        .client
        .post(format!("{}/api/auth/owner/register", h.base_url))
        .json(&json!({
            "nama": "Penyerang",
            "email": "pending.p2a@test.local",
            "password": "PasswordPenyerang999!",
            "nama_bisnis_induk": "Usaha Palsu"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(attacker_reg.status(), StatusCode::CREATED);
    let (after_hash, after_otp): (String, String) = sqlx::query_as(
        "SELECT password_hash, otp_code FROM users WHERE email = 'pending.p2a@test.local'",
    )
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(after_hash, victim_hash);
    assert_eq!(after_otp, "654321");

    // Resend OTP tanpa password ditolak 400
    let resend_no_pw = h
        .client
        .post(format!("{}/api/auth/owner/resend-otp", h.base_url))
        .json(&json!({ "email": "pending.p2a@test.local" }))
        .send()
        .await
        .unwrap();
    assert_eq!(resend_no_pw.status(), StatusCode::BAD_REQUEST);

    // Verifikasi 2FA paralel dengan OTP benar -> hanya 1 yang lulus (single-use atomik)
    let mut otp_tasks = Vec::new();
    for _ in 0..4 {
        let client = h.client.clone();
        let url = format!("{}/api/auth/owner/verify-2fa", h.base_url);
        otp_tasks.push(tokio::spawn(async move {
            client
                .post(url)
                .json(&json!({
                    "email": "pending.p2a@test.local",
                    "password": "PasswordAsli123!",
                    "code_otp": "654321"
                }))
                .send()
                .await
                .unwrap()
                .status()
        }));
    }
    let mut otp_ok = 0usize;
    for task in otp_tasks {
        if task.await.unwrap() == StatusCode::OK {
            otp_ok += 1;
        }
    }
    assert_eq!(otp_ok, 1, "OTP 2FA hanya boleh dikonsumsi satu kali");

    h.teardown().await;
}

#[tokio::test]
async fn test_16_phase2b_qris_decimal_refund_and_hpp() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_16_phase2b_qris_decimal_refund_and_hpp").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner = h.create_owner("Owner P2B", "owner.p2b@test.local").await;
    let unit = h.create_unit(owner, "Cabang P2B").await;
    let barang = h
        .create_product_with_stock(owner, unit, "BRG-1", "Kopi Bubuk", 10_000, 30_000, 10)
        .await;
    let kamera = h
        .create_product_with_stock(owner, unit, "RNT-1", "Kamera DSLR", 50_000, 100_000, 5)
        .await;
    sqlx::query("UPDATE products SET kategori = 'rental' WHERE id = $1")
        .bind(kamera as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let t_owner = h.token_for("owner.p2b@test.local", owner, "owner", owner);

    // 1. High #17: Float 1e30 dan 1e12 ditolak 400 (tidak jadi Rp 0 atau 500 SQL overflow)
    for bad_num in [1e30_f64, 1e12_f64] {
        let shift_bad = h
            .client
            .post(format!("{}/api/pos/shift/buka", h.base_url))
            .bearer_auth(&t_owner)
            .json(&json!({ "unit_id": unit, "modal_awal": bad_num }))
            .send()
            .await
            .unwrap();
        assert_eq!(shift_bad.status(), StatusCode::BAD_REQUEST);

        let prod_bad = h
            .client
            .post(format!("{}/api/produk", h.base_url))
            .bearer_auth(&t_owner)
            .json(&json!({
                "unit_id": unit,
                "sku": format!("BAD-{}", bad_num as u64),
                "nama": "Bad Price",
                "harga_beli": bad_num,
                "harga_jual": 1000.0,
                "stok": 1
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(prod_bad.status(), StatusCode::BAD_REQUEST);
    }

    // 2. High #17: HPP historis tetap menggunakan harga_beli_saat_transaksi meski harga_beli produk diubah
    let sale_barang: Value = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit,
            "items": [{ "produk_id": barang, "jumlah": 2, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(sale_barang["status"], "success");

    // Naikkan harga_beli produk dari 10.000 -> 25.000
    let upd = h
        .client
        .put(format!("{}/api/produk/{barang}", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "unit_id": unit, "harga_beli": 25_000.0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(upd.status(), StatusCode::OK);

    let lap: Value = h
        .client
        .get(format!("{}/api/laporan/keuangan?unit_id={unit}", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    // 2 x 10.000 = 20.000 (bukan 2 x 25.000 = 50.000)
    assert_eq!(lap["data"]["hpp"].as_f64(), Some(20_000.0));

    // 3. High #17: Void transaksi rental memulihkan stok, membatalkan rental_service_orders, & mengurangi omzet unit
    let omzet_before_rental: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT pendapatan_bulan_ini FROM business_units WHERE id = $1")
            .bind(unit as i32)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    let sale_rental: Value = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit,
            "items": [{ "produk_id": kamera, "jumlah": 2, "tipe": "rental", "durasi": 3, "unit_durasi": "jam" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let rental_trx_id = sale_rental["data"]["id"].as_i64().expect("rental trx id");
    assert_eq!(h.get_stock(unit, kamera).await.0, 3);

    let void_rental = h
        .client
        .post(format!("{}/api/transaksi/{rental_trx_id}/refund", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "void": true,
            "idempotency_key": "void-rental-p2b",
            "alasan": "Batal sewa pelanggan"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(void_rental.status(), StatusCode::CREATED);
    // HIGH-03: Void transaksi rental aktif membatalkan order DAN mengembalikan stok fisik (3 -> 5).
    assert_eq!(h.get_stock(unit, kamera).await.0, 5);
    // Order rental menjadi 'cancelled'
    let order_status: String =
        sqlx::query_scalar("SELECT status FROM rental_service_orders WHERE trx_id = $1")
            .bind(rental_trx_id as i32)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(order_status, "cancelled");
    // Omzet unit kembali ke sebelum rental
    let omzet_after_void: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT pendapatan_bulan_ini FROM business_units WHERE id = $1")
            .bind(unit as i32)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(omzet_after_void, omzet_before_rental);

    // 4. High #13: Cancel sesi QRIS yang sudah expired ditolak 409 (status jadi 'expired')
    let static_body = "00020101021126610014COM.GO-JEK.WWW01189360091431234567890210G1234567890303UMI51440014ID.CO.QRIS.WWW0215ID10200123456780303UMI5204581253033605802ID5912WARUNG MAJU6007JAKARTA6105123456304";
    let static_qris = format!(
        "{}{}",
        static_body,
        core_backend::qris_emv::crc16_ccitt(static_body.as_bytes())
    );
    let _ = h
        .client
        .put(format!("{}/api/usaha/{unit}/qris-config", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "qris_static_string": static_qris }))
        .send()
        .await
        .unwrap();
    let created_qris: Value = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit,
            "items": [{ "produk_id": barang, "jumlah": 1, "tipe": "barang" }]
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let pcode = created_qris["data"]["payment_code"]
        .as_str()
        .expect("payment_code")
        .to_string();
    sqlx::query("UPDATE qris_payments SET expires_at = now() - interval '5 seconds' WHERE payment_code = $1")
        .bind(&pcode)
        .execute(&h.pool)
        .await
        .unwrap();
    let cancel_expired = h
        .client
        .post(format!("{}/api/pos/qris/{pcode}/cancel", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(cancel_expired.status(), StatusCode::CONFLICT);
    let expired_status: String =
        sqlx::query_scalar("SELECT status FROM qris_payments WHERE payment_code = $1")
            .bind(&pcode)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(expired_status, "expired");

    // 5. Mode Tagih via QRIS nominal persis (use_unique_code: false -> unique_code = 0)
    let exact_res = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit,
            "items": [{
                "produk_id": null,
                "nama": "Tagihan QRIS Meja 3",
                "jumlah": 1,
                "tipe": "jasa",
                "harga_satuan": 50000.0
            }],
            "keterangan": "Tagihan QRIS Meja 3",
            "use_unique_code": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(exact_res.status(), StatusCode::CREATED);
    let exact_json: Value = exact_res.json().await.unwrap();
    assert_eq!(exact_json["data"]["unique_code"].as_i64(), Some(0));
    assert_eq!(exact_json["data"]["total_amount"].as_f64(), Some(50000.0));
    let exact_payload = exact_json["data"]["qris_payload"].as_str().unwrap_or("");
    assert!(
        exact_payload.contains("5405500005802ID"),
        "QRIS dinamis nominal persis harus memuat tag 54=50000"
    );

    // Tagihan nominal persis yang sama secara bersamaan ditolak 409 Conflict
    let dup_exact = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit,
            "items": [{
                "produk_id": null,
                "nama": "Tagihan Duplikat",
                "jumlah": 1,
                "tipe": "jasa",
                "harga_satuan": 50000.0
            }],
            "use_unique_code": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(dup_exact.status(), StatusCode::CONFLICT);

    h.teardown().await;
}

#[tokio::test]
async fn test_17_phase3_view_trigger_opname_and_manager_unit() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_17_phase3_view_trigger_opname_and_manager_unit").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner = h.create_owner("Owner P3", "owner.p3@test.local").await;
    // Upgrade ke Enterprise agar kuota unit cukup
    sqlx::query("UPDATE users SET tier = 'enterprise' WHERE id = $1")
        .bind(owner as i32)
        .execute(&h.pool)
        .await
        .unwrap();

    let u1 = h.create_unit(owner, "Cabang View Test").await;
    let p1 = h
        .create_product_with_stock(owner, u1, "P3-1", "Produk Satu", 4_000, 10_000, 15)
        .await;
    let _p2 = h
        .create_product_with_stock(owner, u1, "P3-2", "Produk Dua", 5_000, 12_000, 20)
        .await;
    let _p3 = h
        .create_product_with_stock(owner, u1, "P3-3", "Produk Tiga", 6_000, 15_000, 25)
        .await;

    let t_owner = h.token_for("owner.p3@test.local", owner, "owner", owner);

    // 1. Medium: view_ringkasan_unit_usaha tidak mengalami fan-out produk x transaksi
    for nominal in [100_000_i64, 50_000_i64] {
        sqlx::query(
            "INSERT INTO transactions (unit_id, metode_bayar, total, status, tanggal)
             VALUES ($1, 'Tunai', $2, 'selesai', now())",
        )
        .bind(u1 as i32)
        .bind(rust_decimal::Decimal::from(nominal))
        .execute(&h.pool)
        .await
        .unwrap();
    }

    let (total_omzet, total_transaksi, total_item_terdaftar): (rust_decimal::Decimal, i64, i64) =
        sqlx::query_as(
            "SELECT total_omzet, total_transaksi, total_item_terdaftar FROM view_ringkasan_unit_usaha WHERE unit_id = $1",
        )
        .bind(u1 as i32)
        .fetch_one(&h.pool)
        .await
        .unwrap();
    assert_eq!(
        total_omzet,
        rust_decimal::Decimal::from(150_000),
        "total_omzet harus 150.000 (tidak dikalikan 3 produk)"
    );
    assert_eq!(
        total_transaksi, 2,
        "total_transaksi harus 2 (tidak dikalikan 3 produk)"
    );
    assert_eq!(
        total_item_terdaftar, 3,
        "total_item_terdaftar harus 3 (tidak dikalikan 2 transaksi)"
    );

    // 2. Medium: transaksi backdated bulan lampau tidak menghapus pendapatan_bulan_ini
    sqlx::query(
        "INSERT INTO transactions (unit_id, metode_bayar, total, status, tanggal)
         VALUES ($1, 'Tunai', 75000, 'selesai', now() - interval '2 months')",
    )
    .bind(u1 as i32)
    .execute(&h.pool)
    .await
    .unwrap();

    let omzet_bulan_ini: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT pendapatan_bulan_ini FROM business_units WHERE id = $1")
            .bind(u1 as i32)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(
        omzet_bulan_ini,
        rust_decimal::Decimal::from(150_000),
        "transaksi backdated tidak boleh me-reset pendapatan_bulan_ini"
    );

    // 3. Medium: stok opname tetap dapat diambil saat produk terkait dihapus (product_id -> NULL)
    let opname_res = h
        .client
        .post(format!("{}/api/gudang/opname", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": u1,
            "product_id": p1,
            "stok_fisik": 14,
            "alasan": "Selisih uji"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(opname_res.status(), StatusCode::CREATED);

    let del_prod = h
        .client
        .delete(format!("{}/api/produk/{p1}", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap();
    assert_eq!(del_prod.status(), StatusCode::OK);

    let list_opname = h
        .client
        .get(format!("{}/api/gudang/opname?unit_id={u1}", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap();
    assert_eq!(list_opname.status(), StatusCode::OK);
    let opname_json: Value = list_opname.json().await.unwrap();
    let opname_rows = opname_json["data"].as_array().expect("data array");
    assert_eq!(opname_rows.len(), 1);
    assert_eq!(opname_rows[0]["product_id"].as_i64(), Some(0));

    // 4. Medium: manager membuat unit baru -> otomatis mendapat akses user_units,
    //    dan nama unit kosong ditolak 400
    let mgr_id = h
        .create_employee(
            owner,
            "Manager P3",
            "mgr.p3@test.local",
            "PasswordKuat123!",
            "manager",
            &[u1],
        )
        .await;
    let t_mgr = h.token_for("mgr.p3@test.local", mgr_id, "manager", owner);

    let blank_unit = h
        .client
        .post(format!("{}/api/usaha", h.base_url))
        .bearer_auth(&t_mgr)
        .json(&json!({
            "nama": "   ",
            "jenis_usaha": "Retail",
            "lokasi": "Bandung",
            "has_pos": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(blank_unit.status(), StatusCode::BAD_REQUEST);

    let created_by_mgr = h
        .client
        .post(format!("{}/api/usaha", h.base_url))
        .bearer_auth(&t_mgr)
        .json(&json!({
            "nama": "Cabang Baru Manager",
            "jenis_usaha": "Retail",
            "lokasi": "Surabaya",
            "has_pos": true
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(created_by_mgr.status(), StatusCode::CREATED);
    let created_json: Value = created_by_mgr.json().await.unwrap();
    let new_unit_id = created_json["data"]["id"].as_i64().expect("new unit id");

    let get_created = h
        .client
        .get(format!("{}/api/usaha/{new_unit_id}", h.base_url))
        .bearer_auth(&t_mgr)
        .send()
        .await
        .unwrap();
    assert_eq!(
        get_created.status(),
        StatusCode::OK,
        "manager harus otomatis punya akses ke unit yang baru dibuatnya"
    );

    // 5. Produk bertipe 'jasa' tersimpan dengan tipe & satuan, stok=0,
    //    tidak muncul di /api/produk/kritis, dan tetap bisa di-checkout tanpa error stok
    let create_jasa = h
        .client
        .post(format!("{}/api/produk", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": u1,
            "nama": "Servis AC Standar",
            "sku": "JSA-AC-01",
            "harga_beli": 0.0,
            "harga_jual": 75000.0,
            "stok": 0,
            "min_stok": 0,
            "tipe": "jasa",
            "satuan": "layanan"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_jasa.status(), StatusCode::CREATED);
    let jasa_json: Value = create_jasa.json().await.unwrap();
    let jasa_id = jasa_json["data"]["id"].as_i64().expect("jasa product id");
    assert_eq!(jasa_json["data"]["tipe"], "jasa");
    assert_eq!(jasa_json["data"]["satuan"], "layanan");
    assert_eq!(jasa_json["data"]["stok"], 0);

    let kritis_resp = h
        .client
        .get(format!("{}/api/produk/low-stock?unit_id={u1}", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap();
    assert_eq!(kritis_resp.status(), StatusCode::OK);
    let kritis_json: Value = kritis_resp.json().await.unwrap();
    let kritis_list = kritis_json["data"].as_array().expect("kritis array");
    assert!(
        !kritis_list.iter().any(|p| p["id"].as_i64() == Some(jasa_id)),
        "produk jasa tidak boleh masuk daftar stok kritis"
    );

    let checkout_jasa = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": u1,
            "metode_pembayaran": "Tunai",
            "items": [{
                "produk_id": jasa_id,
                "nama": "Servis AC Standar",
                "jumlah": 2,
                "tipe": "jasa",
                "harga_satuan": 75000.0
            }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(
        checkout_jasa.status(),
        StatusCode::CREATED,
        "checkout item jasa dari katalog harus sukses meski stok = 0"
    );

    // 6. Opsi A (Restok Langsung): permintaan tambah stok -> ditolak self-approve oleh Manager,
    //    disetujui Kepala Gudang -> stok inventories otomatis bertambah + anti double-approve (409),
    //    dan item jasa tidak bisa diajukan restok (400)
    let restock_prod_id = h
        .create_product_with_stock(owner, u1, "RST-01", "Susu UHT 1L", 14_000, 20_000, 5)
        .await;
    let gudang_id = h
        .create_employee(
            owner,
            "Kepala Gudang P3",
            "gudang.p3@test.local",
            "PasswordKuat123!",
            "kepala_gudang",
            &[u1],
        )
        .await;
    let t_gudang = h.token_for("gudang.p3@test.local", gudang_id, "kepala_gudang", owner);

    // Pendaftaran karyawan dengan role auditor yang sudah dihapus harus ditolak (422)
    let bad_role = h
        .client
        .post(format!("{}/api/karyawan", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "nama": "Eks Auditor",
            "email": "ex.auditor@test.local",
            "password": "PasswordKuat123!",
            "peran": "auditor",
            "unit_akses_ids": [u1]
        }))
        .send()
        .await
        .unwrap();
    assert!(bad_role.status().is_client_error());

    // Jasa tidak boleh diajukan permintaan stok
    let jasa_req = h
        .client
        .post(format!("{}/api/gudang/permintaan", h.base_url))
        .bearer_auth(&t_mgr)
        .json(&json!({
            "unit_id": u1,
            "product_id": jasa_id,
            "nama_produk": "Servis AC Standar",
            "jumlah_diminta": 5,
            "alasan": "Tidak relevan"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(jasa_req.status(), StatusCode::BAD_REQUEST);

    // Manager mengajukan restok +15 untuk Susu UHT 1L (stok awal 5)
    let create_req = h
        .client
        .post(format!("{}/api/gudang/permintaan", h.base_url))
        .bearer_auth(&t_mgr)
        .json(&json!({
            "unit_id": u1,
            "product_id": restock_prod_id,
            "nama_produk": "Susu UHT 1L",
            "jumlah_diminta": 15,
            "alasan": "Promo akhir pekan"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_req.status(), StatusCode::CREATED);
    let req_json: Value = create_req.json().await.unwrap();
    let req_id = req_json["data"]["id"].as_i64().expect("stock request id");
    assert_eq!(req_json["data"]["product_id"].as_i64(), Some(restock_prod_id));

    // Manager tidak boleh menyetujui sendiri permintaan stok
    let self_approve = h
        .client
        .patch(format!("{}/api/gudang/permintaan/{req_id}/status", h.base_url))
        .bearer_auth(&t_mgr)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(self_approve.status(), StatusCode::FORBIDDEN);

    // Kepala Gudang menyetujui -> stok otomatis bertambah dari 5 menjadi 20
    let approve_req = h
        .client
        .patch(format!("{}/api/gudang/permintaan/{req_id}/status", h.base_url))
        .bearer_auth(&t_gudang)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve_req.status(), StatusCode::OK);
    let approve_json: Value = approve_req.json().await.unwrap();
    assert_eq!(approve_json["data"]["status"], "disetujui");
    assert_eq!(approve_json["data"]["diproses_oleh"], "Kepala Gudang P3");
    assert_eq!(h.get_stock(u1, restock_prod_id).await, (20, 0));

    // Percobaan approve ulang harus ditolak 409 Conflict dan stok tetap 20 (anti double-restock)
    let double_approve = h
        .client
        .patch(format!("{}/api/gudang/permintaan/{req_id}/status", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(double_approve.status(), StatusCode::CONFLICT);
    assert_eq!(h.get_stock(u1, restock_prod_id).await, (20, 0));

    // Penolakan permintaan stok tidak mengubah stok
    let create_req2 = h
        .client
        .post(format!("{}/api/gudang/permintaan", h.base_url))
        .bearer_auth(&t_mgr)
        .json(&json!({
            "unit_id": u1,
            "product_id": restock_prod_id,
            "nama_produk": "Susu UHT 1L",
            "jumlah_diminta": 50,
            "alasan": "Terlalu banyak"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_req2.status(), StatusCode::CREATED);
    let req2_id = create_req2.json::<Value>().await.unwrap()["data"]["id"]
        .as_i64()
        .unwrap();
    let reject_req2 = h
        .client
        .patch(format!("{}/api/gudang/permintaan/{req2_id}/status", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "status": "ditolak" }))
        .send()
        .await
        .unwrap();
    assert_eq!(reject_req2.status(), StatusCode::OK);
    assert_eq!(h.get_stock(u1, restock_prod_id).await, (20, 0));

    h.teardown().await;
}

#[tokio::test]
async fn test_18_cross_branch_stock_transfer_request_and_mutasi() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_18_cross_branch_stock_transfer_request_and_mutasi").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;

    let owner_id = h
        .create_owner("Owner Lintas Cabang", "owner.cross@test.local")
        .await;
    let unit_a = h.create_unit(owner_id, "Gudang Pusat A").await;
    let unit_b = h.create_unit(owner_id, "Cabang Toko B").await;

    // Manajer A hanya punya akses ke Unit A; Manajer B hanya punya akses ke Unit B
    let mgr_a_id = h
        .create_employee(
            owner_id,
            "Manajer A",
            "mgr.a@test.local",
            "PasswordKuat123!",
            "manager",
            &[unit_a],
        )
        .await;
    let mgr_b_id = h
        .create_employee(
            owner_id,
            "Manajer B",
            "mgr.b@test.local",
            "PasswordKuat123!",
            "manager",
            &[unit_b],
        )
        .await;

    let prod_id = h
        .create_product_with_stock(
            owner_id,
            unit_a,
            "KOP-1KG",
            "Biji Kopi Arabika 1kg",
            90_000,
            135_000,
            12,
        )
        .await;

    let t_owner = h.token_for("owner.cross@test.local", owner_id, "owner", owner_id);
    let t_mgr_a = h.token_for("mgr.a@test.local", mgr_a_id, "manager", owner_id);
    let t_mgr_b = h.token_for("mgr.b@test.local", mgr_b_id, "manager", owner_id);

    // 1. Manajer B dapat melihat direktori unit mitra (Unit A & Unit B) dan katalog stok Unit A
    let units_resp = h
        .client
        .get(format!("{}/api/gudang/units", h.base_url))
        .bearer_auth(&t_mgr_b)
        .send()
        .await
        .unwrap();
    assert_eq!(units_resp.status(), StatusCode::OK);
    let units_json: Value = units_resp.json().await.unwrap();
    assert_eq!(units_json["data"].as_array().unwrap().len(), 2);

    let src_prods = h
        .client
        .get(format!("{}/api/gudang/unit-products?unit_id={unit_a}", h.base_url))
        .bearer_auth(&t_mgr_b)
        .send()
        .await
        .unwrap();
    assert_eq!(src_prods.status(), StatusCode::OK);
    let src_prods_json: Value = src_prods.json().await.unwrap();
    assert_eq!(src_prods_json["data"][0]["stok_tersedia"].as_i64(), Some(12));

    // 2. Manajer B (akses Unit B saja) mengajukan permintaan stok DARI Unit A KE Unit B
    let create_req = h
        .client
        .post(format!("{}/api/gudang/transfer", h.base_url))
        .bearer_auth(&t_mgr_b)
        .json(&json!({
            "unit_asal_id": unit_a,
            "unit_tujuan_id": unit_b,
            "produk_id": prod_id,
            "jumlah": 5
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(create_req.status(), StatusCode::CREATED);
    let tr_id = create_req.json::<Value>().await.unwrap()["data"]["id"]
        .as_i64()
        .unwrap();

    // 3. Manajer B TIDAK boleh menyetujui sendiri transfer dari Unit A -> 403 Forbidden
    let self_approve = h
        .client
        .patch(format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url))
        .bearer_auth(&t_mgr_b)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(self_approve.status(), StatusCode::FORBIDDEN);

    // 4. Manajer A (Unit Asal) menyetujui -> reserved_qty = 5, lalu mengirim -> qty = 7, reserved = 0
    let approve_a = h
        .client
        .patch(format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url))
        .bearer_auth(&t_mgr_a)
        .json(&json!({ "status": "disetujui" }))
        .send()
        .await
        .unwrap();
    assert_eq!(approve_a.status(), StatusCode::OK);
    assert_eq!(h.get_stock(unit_a, prod_id).await, (12, 5));

    let ship_a = h
        .client
        .patch(format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url))
        .bearer_auth(&t_mgr_a)
        .json(&json!({ "status": "dikirim" }))
        .send()
        .await
        .unwrap();
    assert_eq!(ship_a.status(), StatusCode::OK);
    assert_eq!(h.get_stock(unit_a, prod_id).await, (7, 0));

    // 5. Manajer A TIDAK boleh mengonfirmasi penerimaan untuk Unit B -> 403 Forbidden
    let wrong_receive = h
        .client
        .patch(format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url))
        .bearer_auth(&t_mgr_a)
        .json(&json!({ "status": "diterima" }))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong_receive.status(), StatusCode::FORBIDDEN);

    // 6. Manajer B (Unit Tujuan) mengonfirmasi penerimaan -> stok Unit B menjadi 5
    let receive_b = h
        .client
        .patch(format!("{}/api/gudang/transfer/{tr_id}/status", h.base_url))
        .bearer_auth(&t_mgr_b)
        .json(&json!({ "status": "diterima" }))
        .send()
        .await
        .unwrap();
    assert_eq!(receive_b.status(), StatusCode::OK);
    assert_eq!(h.get_stock(unit_a, prod_id).await, (7, 0));
    assert_eq!(h.get_stock(unit_b, prod_id).await, (5, 0));

    // 7. GET /api/produk (tanpa unit_id) untuk Owner menampilkan stok di KEDUA unit (tidak terpotong DISTINCT ON)
    let all_prods = h
        .client
        .get(format!("{}/api/produk", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap();
    assert_eq!(all_prods.status(), StatusCode::OK);
    let all_prods_json: Value = all_prods.json().await.unwrap();
    let prod_rows = all_prods_json["data"].as_array().unwrap();
    assert_eq!(prod_rows.len(), 2);

    // 8. Mutasi Unit A mencatat KELUAR 5 dan Mutasi Unit B mencatat MASUK 5
    let mut_a: Value = h
        .client
        .get(format!("{}/api/gudang/mutasi?unit_id={unit_a}", h.base_url))
        .bearer_auth(&t_mgr_a)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mut_a["data"][0]["jenis"], "KELUAR");
    assert_eq!(mut_a["data"][0]["jumlah"].as_i64(), Some(5));

    let mut_b: Value = h
        .client
        .get(format!("{}/api/gudang/mutasi?unit_id={unit_b}", h.base_url))
        .bearer_auth(&t_mgr_b)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(mut_b["data"][0]["jenis"], "MASUK");
    assert_eq!(mut_b["data"][0]["jumlah"].as_i64(), Some(5));

    // 9. Transfer item bertipe jasa harus ditolak 400 Bad Request
    let jasa_resp = h
        .client
        .post(format!("{}/api/produk", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit_a,
            "nama": "Jasa Kalibrasi Mesin",
            "sku": "JSA-KAL-1",
            "harga_beli": 0,
            "harga_jual": 100000,
            "stok": 0,
            "min_stok": 0,
            "tipe": "jasa"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(jasa_resp.status(), StatusCode::CREATED);
    let jasa_id = jasa_resp.json::<Value>().await.unwrap()["data"]["id"]
        .as_i64()
        .unwrap();
    let tr_jasa = h
        .client
        .post(format!("{}/api/gudang/transfer", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_asal_id": unit_a,
            "unit_tujuan_id": unit_b,
            "produk_id": jasa_id,
            "jumlah": 1
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(tr_jasa.status(), StatusCode::BAD_REQUEST);

    h.teardown().await;
}

#[tokio::test]
async fn test_19_priority_security_and_integrity_fixes() {
    let Some(cluster) =
        acquire_cluster_or_skip("test_19_priority_security_and_integrity_fixes").await
    else {
        return;
    };
    std::env::set_var("BILLING_ADMIN_SECRET", "billing-secret-priority-19");
    let h = TestHarness::spawn(cluster).await;
    std::env::remove_var("BILLING_ADMIN_SECRET");

    let owner = h
        .create_owner("Owner Priority", "owner.prio@test.local")
        .await;
    let t_owner = h.token_for("owner.prio@test.local", owner, "owner", owner);

    // 1. CRIT-01: upgrade-tier dengan X-Billing-Token sah sukses (RETURNING nama_perusahaan)
    let upg = h
        .client
        .post(format!("{}/api/auth/owner/upgrade-tier", h.base_url))
        .bearer_auth(&t_owner)
        .header("x-billing-token", "billing-secret-priority-19")
        .json(&json!({ "paket_baru": "enterprise" }))
        .send()
        .await
        .unwrap();
    assert_eq!(upg.status(), StatusCode::OK);
    let upg_json: Value = upg.json().await.unwrap();
    assert_eq!(upg_json["data"]["paket"], "enterprise");
    assert_eq!(upg_json["data"]["nama_bisnis"], "PT Test Isolasi");

    let u1 = h.create_unit(owner, "Cabang Alpha").await;
    let u2 = h.create_unit(owner, "Cabang Beta").await;

    let mgr1 = h
        .create_employee(
            owner,
            "Manager Alpha",
            "mgr.alpha@test.local",
            "PasswordKuat123!",
            "manager",
            &[u1],
        )
        .await;
    let _mgr2 = h
        .create_employee(
            owner,
            "Manager Beta",
            "mgr.beta@test.local",
            "PasswordKuat123!",
            "manager",
            &[u2],
        )
        .await;
    let kasir1 = h
        .create_employee(
            owner,
            "Kasir Alpha",
            "kasir.alpha@test.local",
            "PasswordKuat123!",
            "kasir",
            &[u1],
        )
        .await;
    let _kasir2 = h
        .create_employee(
            owner,
            "Kasir Beta",
            "kasir.beta@test.local",
            "PasswordKuat123!",
            "kasir",
            &[u2],
        )
        .await;
    let t_mgr1 = h.token_for("mgr.alpha@test.local", mgr1, "manager", owner);
    let t_kasir1 = h.token_for("kasir.alpha@test.local", kasir1, "kasir", owner);

    // 2. CRIT-03: Buka shift kasir1 dulu (HIGH-01), lalu spoofing tipe='jasa' untuk produk barang tetap potong stok & dicatat sebagai barang
    let shift_prio = h
        .client
        .post(format!("{}/api/pos/shift/buka", h.base_url))
        .bearer_auth(&t_kasir1)
        .json(&json!({ "unit_id": u1, "modal_awal": 50_000.0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(shift_prio.status(), StatusCode::CREATED);

    let barang = h
        .create_product_with_stock(owner, u1, "PRIO-BRG", "Beras Premium", 50_000, 75_000, 10)
        .await;
    let spoof_res = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir1)
        .json(&json!({
            "unit_id": u1,
            "items": [{
                "produk_id": barang,
                "jumlah": 3,
                "tipe": "jasa",
                "harga_satuan": 1.0
            }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(spoof_res.status(), StatusCode::CREATED);
    let spoof_json: Value = spoof_res.json().await.unwrap();
    assert_eq!(spoof_json["data"]["jumlah"].as_f64(), Some(225_000.0));
    assert_eq!(h.get_stock(u1, barang).await.0, 7);

    // CRIT-03: Rental katalog mengalikan harga_jual DB dengan durasi & mengabaikan harga client
    let rental_prod = h
        .create_product_with_stock(owner, u1, "PRIO-RNT", "Proyektor HD", 100_000, 50_000, 4)
        .await;
    sqlx::query("UPDATE products SET kategori = 'rental' WHERE id = $1")
        .bind(rental_prod as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let rental_res = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir1)
        .json(&json!({
            "unit_id": u1,
            "items": [{
                "produk_id": rental_prod,
                "jumlah": 1,
                "tipe": "barang",
                "harga_satuan": 100.0,
                "durasi": 3,
                "unit_durasi": "jam"
            }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rental_res.status(), StatusCode::CREATED);
    let rental_json: Value = rental_res.json().await.unwrap();
    assert_eq!(rental_json["data"]["jumlah"].as_f64(), Some(150_000.0));
    assert_eq!(h.get_stock(u1, rental_prod).await.0, 3);
    let rental_trx_id = rental_json["data"]["id"].as_i64().unwrap();

    // 3. HIGH-03: Jika aset rental sudah dikembalikan via /rental/return, void tidak boleh double-restore stok
    let order_id: i32 = sqlx::query_scalar(
        "SELECT id FROM rental_service_orders WHERE trx_id = $1 AND order_type = 'rental'",
    )
    .bind(rental_trx_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    let ret = h
        .client
        .post(format!("{}/api/pos/rental/return", h.base_url))
        .bearer_auth(&t_kasir1)
        .json(&json!({ "order_id": order_id }))
        .send()
        .await
        .unwrap();
    assert_eq!(ret.status(), StatusCode::OK);
    assert_eq!(h.get_stock(u1, rental_prod).await.0, 4);

    let void_after_return = h
        .client
        .post(format!("{}/api/transaksi/{rental_trx_id}/refund", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "void": true,
            "idempotency_key": "void-after-return-prio",
            "alasan": "Refund setelah aset kembali"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(void_after_return.status(), StatusCode::CREATED);
    assert_eq!(
        h.get_stock(u1, rental_prod).await.0,
        4,
        "Void setelah aset rental dikembalikan tidak boleh menambah stok dua kali"
    );

    // 4. HIGH-01 (Opsi A): Manager ditolak 403 di AI Chat, Reallocation, What-If, Audit Logs
    assert_eq!(
        h.client
            .post(format!("{}/api/ai/chat", h.base_url))
            .bearer_auth(&t_mgr1)
            .json(&json!({ "message": "Ringkas omzet" }))
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .get(format!("{}/api/ai/reallocation", h.base_url))
            .bearer_auth(&t_mgr1)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        h.client
            .get(format!("{}/api/audit-logs", h.base_url))
            .bearer_auth(&t_mgr1)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    // Kasir ditolak 403 di /api/ai/forecast
    assert_eq!(
        h.client
            .get(format!("{}/api/ai/forecast/{u1}", h.base_url))
            .bearer_auth(&t_kasir1)
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    // Manager GET /api/karyawan hanya melihat staf cabang Alpha (tidak melihat mgr2 / kasir2)
    let mgr_emps: Value = h
        .client
        .get(format!("{}/api/karyawan", h.base_url))
        .bearer_auth(&t_mgr1)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let mgr_emp_emails: Vec<&str> = mgr_emps["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["email"].as_str())
        .collect();
    assert_eq!(mgr_emp_emails, vec!["kasir.alpha@test.local"]);

    // Manager tidak boleh mengubah master produk jika produk juga ada di cabang lain (u2)
    sqlx::query("INSERT INTO inventories (unit_id, product_id, qty, min_stock) VALUES ($1, $2, 5, 2)")
        .bind(u2 as i32)
        .bind(barang as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let mgr_edit_shared = h
        .client
        .put(format!("{}/api/produk/{barang}", h.base_url))
        .bearer_auth(&t_mgr1)
        .json(&json!({ "harga_jual": 99_000.0 }))
        .send()
        .await
        .unwrap();
    assert_eq!(mgr_edit_shared.status(), StatusCode::FORBIDDEN);

    // 5. HIGH-02: Dua unit dengan gobiz_merchant_id sama tidak boleh punya pending QRIS nominal sama
    let static_body = "00020101021126610014COM.GO-JEK.WWW01189360091431234567890210G1234567890303UMI51440014ID.CO.QRIS.WWW0215ID10200123456780303UMI5204581253033605802ID5912WARUNG MAJU6007JAKARTA6105123456304";
    let static_qris = format!(
        "{}{}",
        static_body,
        core_backend::qris_emv::crc16_ccitt(static_body.as_bytes())
    );
    for uid in [u1, u2] {
        let _ = h
            .client
            .put(format!("{}/api/usaha/{uid}/qris-config", h.base_url))
            .bearer_auth(&t_owner)
            .json(&json!({ "qris_static_string": static_qris }))
            .send()
            .await
            .unwrap();
        sqlx::query("UPDATE unit_gobiz_configs SET gobiz_merchant_id = 'MERCH-SHARED-1' WHERE unit_id = $1")
            .bind(uid as i32)
            .execute(&h.pool)
            .await
            .unwrap();
    }
    let q1 = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": u1,
            "items": [{ "nama": "Tagihan A", "jumlah": 1, "tipe": "jasa", "harga_satuan": 25000.0 }],
            "use_unique_code": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(q1.status(), StatusCode::CREATED);
    let q2 = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": u2,
            "items": [{ "nama": "Tagihan B", "jumlah": 1, "tipe": "jasa", "harga_satuan": 25000.0 }],
            "use_unique_code": false
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(q2.status(), StatusCode::CONFLICT);

    // 6. HIGH-08: Laporan keuangan menyertakan performa_unit & rincian_pengeluaran_per_kategori
    sqlx::query(
        "INSERT INTO cash_flows (unit_id, jenis, kategori, jumlah, tanggal)
         VALUES ($1, 'keluar', 'Listrik & Air', 40000, CURRENT_DATE)",
    )
    .bind(u1 as i32)
    .execute(&h.pool)
    .await
    .unwrap();
    let lap: Value = h
        .client
        .get(format!("{}/api/laporan/keuangan", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let perf = lap["data"]["performa_unit"]
        .as_array()
        .expect("performa_unit wajib ada");
    assert_eq!(perf.len(), 1);
    assert_eq!(perf[0]["nama_unit"], "Cabang Alpha");
    assert_eq!(perf[0]["pemasukan"].as_f64(), Some(225_000.0));
    assert_eq!(perf[0]["pengeluaran"].as_f64(), Some(40_000.0));
    assert_eq!(perf[0]["laba_bersih"].as_f64(), Some(185_000.0));

    h.teardown().await;
}

#[tokio::test]
async fn test_20_audit_remediation_hardening_and_qris_hold() {
    let Some(cluster) = acquire_cluster_or_skip("test_20_audit_remediation_hardening_and_qris_hold").await
    else {
        return;
    };
    let h = TestHarness::spawn(cluster).await;
    let owner_id = h
        .create_owner("Owner Audit", "owner.audit@test.local")
        .await;
    let t_owner = h.token_for("owner.audit@test.local", owner_id, "owner", owner_id);
    let unit_id = h.create_unit(owner_id, "Cabang Audit").await;
    let prod_id = h
        .create_product_with_stock(owner_id, unit_id, "AUD-001", "Produk Terakhir", 6000, 10000, 1)
        .await;
    let rental_id = h
        .create_product_with_stock(owner_id, unit_id, "RNT-AUD", "Kamera Audit", 20000, 50000, 2)
        .await;
    sqlx::query("UPDATE products SET kategori = 'rental' WHERE id = $1")
        .bind(rental_id as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let jasa_id = h
        .create_product_with_stock(owner_id, unit_id, "JSA-AUD", "Jasa Audit", 10000, 30000, 0)
        .await;
    sqlx::query("UPDATE products SET kategori = 'jasa' WHERE id = $1")
        .bind(jasa_id as i32)
        .execute(&h.pool)
        .await
        .unwrap();

    // 1. HIGH-02: import_produk menolak float ekstrem (1e30) dan SKU duplikat case-insensitive
    let imp_overflow = h
        .client
        .post(format!("{}/api/produk/import", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit_id,
            "rows": [{
                "sku": "IMP-EXT",
                "nama": "Ekstrem",
                "harga_beli": 1e30,
                "harga_jual": 5000.0,
                "stok": 5
            }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(imp_overflow.status(), StatusCode::BAD_REQUEST);

    let imp_dup_ci = h
        .client
        .post(format!("{}/api/produk/import", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit_id,
            "rows": [{
                "sku": "aud-001",
                "nama": "Duplikat Beda Kapital",
                "harga_beli": 5000.0,
                "harga_jual": 10000.0,
                "stok": 5
            }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(imp_dup_ci.status(), StatusCode::BAD_REQUEST);

    // 2. HIGH-04: QRIS pending mereservasi stok, memblokir checkout tunai bersamaan, lalu melepas saat dibatalkan
    let body = "00020101021126610014COM.GO-JEK.WWW01189360091431234567890210G1234567890303UMI51440014ID.CO.QRIS.WWW0215ID10200123456780303UMI5204581253033605802ID5912WARUNG MAJU6007JAKARTA6105123456304";
    let static_qris = format!("{}{}", body, core_backend::qris_emv::crc16_ccitt(body.as_bytes()));
    let cfg_res = h
        .client
        .put(format!("{}/api/usaha/{unit_id}/qris-config", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({ "qris_static_string": static_qris }))
        .send()
        .await
        .unwrap();
    assert_eq!(cfg_res.status(), StatusCode::OK);

    let qris_res = h
        .client
        .post(format!("{}/api/pos/qris/create", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit_id,
            "items": [{ "produk_id": prod_id, "jumlah": 1, "tipe": "barang" }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(qris_res.status(), StatusCode::CREATED);
    let qris_json: Value = qris_res.json().await.unwrap();
    let payment_code = qris_json["data"]["payment_code"].as_str().unwrap().to_string();

    let reserved_now: i32 = sqlx::query_scalar(
        "SELECT reserved_qty FROM inventories WHERE unit_id = $1 AND product_id = $2",
    )
    .bind(unit_id as i32)
    .bind(prod_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(reserved_now, 1);

    // Checkout tunai untuk stok terakhir wajib ditolak karena direservasi QRIS pending
    let cash_blocked = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit_id,
            "items": [{ "produk_id": prod_id, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(cash_blocked.status(), StatusCode::BAD_REQUEST);

    // Cancel QRIS wajib melepaskan reserved_qty menjadi 0
    let cancel_res = h
        .client
        .post(format!("{}/api/pos/qris/{payment_code}/cancel", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap();
    assert_eq!(cancel_res.status(), StatusCode::OK);

    let reserved_after_cancel: i32 = sqlx::query_scalar(
        "SELECT reserved_qty FROM inventories WHERE unit_id = $1 AND product_id = $2",
    )
    .bind(unit_id as i32)
    .bind(prod_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(reserved_after_cancel, 0);

    // 3. HIGH-03 & LOW-01: Shift buka -> Kasir diskon > 20% ditolak 403 -> Checkout valid -> Tutup shift mengembalikan nilai nyata
    let kasir_id = h
        .create_employee(owner_id, "Kasir Audit", "kasir.audit@test.local", "KasirAudit123!", "kasir", &[unit_id])
        .await;
    let t_kasir = h.token_for("kasir.audit@test.local", kasir_id, "kasir", owner_id);

    let shift_open: Value = h
        .client
        .post(format!("{}/api/pos/shift/buka", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({ "unit_id": unit_id, "modal_awal": 100000.0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let shift_id = shift_open["data"]["id"].as_i64().unwrap();

    let high_disc = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({
            "unit_id": unit_id,
            "items": [{ "produk_id": prod_id, "jumlah": 1, "tipe": "barang" }],
            "diskon_nominal": 5000.0,
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(high_disc.status(), StatusCode::FORBIDDEN);

    let rental_trx: Value = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({
            "unit_id": unit_id,
            "items": [{ "produk_id": rental_id, "jumlah": 1, "tipe": "rental", "durasi": 1, "unit_durasi": "hari" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let trx_id = rental_trx["data"]["id"].as_i64().unwrap();

    let closed_shift: Value = h
        .client
        .post(format!("{}/api/pos/shift/tutup", h.base_url))
        .bearer_auth(&t_kasir)
        .json(&json!({ "shift_id": shift_id, "uang_fisik_laci": 150000.0 }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(closed_shift["data"]["unit_id"].as_i64(), Some(unit_id));
    assert_eq!(closed_shift["data"]["modal_awal"].as_f64(), Some(100000.0));
    assert_eq!(closed_shift["data"]["total_penjualan_tunai"].as_f64(), Some(50000.0));
    assert_eq!(closed_shift["data"]["total_transaksi"].as_i64(), Some(1));
    assert_eq!(closed_shift["data"]["selisih"].as_f64(), Some(0.0));

    // 4. MEDIUM-03: Refund menolak item ID asing (400) & void transaksi rental membatalkan order + restore stok
    let foreign_refund = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "alasan": "Uji item asing",
            "idempotency_key": "ref-foreign-1",
            "void": false,
            "items": [{ "transaction_item_id": 999999, "qty": 1 }]
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(foreign_refund.status(), StatusCode::BAD_REQUEST);

    let rental_refund = h
        .client
        .post(format!("{}/api/transaksi/{trx_id}/refund", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "alasan": "Void batal sewa penuh",
            "idempotency_key": "ref-rental-void-full",
            "void": true,
            "items": []
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(rental_refund.status(), StatusCode::CREATED);

    let rental_qty_restored: i32 = sqlx::query_scalar(
        "SELECT qty FROM inventories WHERE unit_id = $1 AND product_id = $2",
    )
    .bind(unit_id as i32)
    .bind(rental_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(rental_qty_restored, 2);

    let rental_order_status: String = sqlx::query_scalar(
        "SELECT status FROM rental_service_orders WHERE trx_id = $1 LIMIT 1",
    )
    .bind(trx_id as i32)
    .fetch_one(&h.pool)
    .await
    .unwrap();
    assert_eq!(rental_order_status, "cancelled");

    // 5. HIGH-01: Checkout pada unit has_pos = false wajib ditolak 400
    sqlx::query("UPDATE business_units SET has_pos = false WHERE id = $1")
        .bind(unit_id as i32)
        .execute(&h.pool)
        .await
        .unwrap();
    let no_pos_res = h
        .client
        .post(format!("{}/api/pos/checkout", h.base_url))
        .bearer_auth(&t_owner)
        .json(&json!({
            "unit_id": unit_id,
            "items": [{ "produk_id": prod_id, "jumlah": 1, "tipe": "barang" }],
            "metode_pembayaran": "Tunai"
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(no_pos_res.status(), StatusCode::BAD_REQUEST);

    // 6. MEDIUM-01 & MEDIUM-02: Dashboard CTE tidak menghitung produk 'jasa' (qty=0) sebagai produk kritis
    let dash: Value = h
        .client
        .get(format!("{}/api/dashboard/summary", h.base_url))
        .bearer_auth(&t_owner)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    // Hanya prod_id (qty=1 <= 5) & rental_id (qty=2 <= 5) yang kritis; jasa_id (qty=0) wajib dikecualikan -> 2, bukan 3
    assert_eq!(dash["data"]["total_produk_kritis"].as_u64(), Some(2));

    h.teardown().await;
}
