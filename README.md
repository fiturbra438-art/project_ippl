# Sistem Manajemen Multi-Usaha (Multi-Business Management System)

Platform terintegrasi *multi-tenant* dan *multi-branch* untuk mengelola berbagai unit usaha (**Retail/Kelontong, F&B, Rental/Penyewaan, dan Jasa/Servis**) dengan dukungan POS (*Point of Sale*), pembayaran **QRIS Dinamis terintegrasi GoBiz**, sistem refund/void idempoten, manajemen inventaris & pergudangan terpadu, analitik portofolio keuangan, serta layanan kecerdasan buatan (**AI Assistant, Forecasting, Realokasi Stok, Deteksi Anomali, dan Simulasi What-If**).

---

## 🏗 Arsitektur Sistem

Proyek ini dibangun menggunakan arsitektur monorepo modular:

```text
IPPL/
├── sistem-multi-usaha/
│   ├── backend/
│   │   ├── core/          # High-performance Core Backend (Rust - Axum 0.7, Tokio, SQLx 0.8)
│   │   └── ai/            # AI Microservice & Data Analytics (Python 3 - FastAPI, SQLAlchemy, Google Gemini)
│   └── frontend/          # Responsive Multiplatform UI (Flutter 3 - Web, Desktop & Mobile)
├── scripts/               # Skrip operasional (backup terenkripsi, drill restore staging, deploy VPS)
├── Caddyfile              # Reverse proxy produksi (Auto-TLS, security headers, blokir /metrics publik)
├── docker-compose.yml     # Orkestrasi lokal (PostgreSQL 16, Core Backend, AI Service)
├── docker-compose.prod.yml
└── docker-compose.tunnel.yml
```

### 1. **Core Backend (`sistem-multi-usaha/backend/core`)**
- **Teknologi:** Rust (Edition 2021), Axum `0.7`, Tokio, SQLx `0.8` (PostgreSQL 16), `rust_decimal`, Tower-HTTP, `jsonwebtoken` (HS256), `bcrypt`, `aes-gcm` (AES-256-GCM), `image` + `rqrr` (decoder gambar QRIS), `lettre` + `reqwest`, `tracing`, Prometheus `/metrics`.
- **Fungsi Utama:**
  - **Autentikasi, 2FA OTP & RBAC Multi-Tenant:** Registrasi/login Owner dengan verifikasi 2FA OTP via Email (Resend API + fallback SMTP), manajemen kuota tier langganan (`free`, `pro`, `enterprise`), login Karyawan (`manager`, `kepala_gudang`, `kasir`) dengan *platform guard* Web untuk kasir, manajemen karyawan atomik dalam transaksi SQL, serta rate limiter berbasis akun & IP dengan proteksi eviction.
  - **Manajemen Unit Usaha & Produk:** Dukungan multi-sektor (Retail, F&B, Rental, Jasa), impor CSV produk batch (*all-or-nothing* dengan validasi `NUMERIC(14,2)` dan cek SKU *case-insensitive*), serta peringatan stok kritis (otomatis mengecualikan kategori `jasa`).
  - **POS Engine & Shift Kasir:** Validasi unit aktif (`status = true`, `has_pos = true`), kewajiban shift kasir terbuka untuk role `kasir`, pembatasan diskon kasir (`MAX_CASHIER_DISCOUNT_PERCENT`, default `20%`), audit log otomatis untuk item ad-hoc, manajemen order aktif rental & jasa (pengembalian rental dengan denda, status jasa, dan kalkulasi *overdue* berbasis waktu PostgreSQL), serta tutup shift dengan perhitungan selisih laci nyata.
  - **Pembayaran QRIS Dinamis EMVCo & GoBiz:** Generator payload QRIS EMVCo dinamis (kode unik `1..99` atau nominal pas), upload & decode gambar QRIS statis, enkripsi token GoBiz dengan AES-256-GCM, *background watcher* polling mutasi, serta **reservasi stok sementara (*soft hold*)** di `inventories.reserved_qty` selama sesi QRIS pending (otomatis dilepas saat cancel, expired, atau finalisasi checkout).
  - **Refund & Void Idempoten:** Refund parsial maupun void penuh berbasis `idempotency_key` dengan validasi item transaksi ketat, pemulihan stok barang, dan pembatalan/pemulihan order rental saat void.
  - **Manajemen Gudang:** Permintaan restok + approval, stok opname yang menghormati `reserved_qty`, dan transfer stok antar cabang berstatus (`pending` → `disetujui` → `dikirim` → `diterima`/`ditolak`/`dibatalkan`).
  - **Dashboard, Laporan & Observability:** Dashboard konsolidasi berbasis query SQL CTE agregat (tanpa N+1), laporan keuangan, sanitasi error SQL, audit log aktivitas, serta serving langsung build Flutter Web sebagai fallback SPA.

### 2. **AI & Analytics Service (`sistem-multi-usaha/backend/ai`)**
- **Teknologi:** Python 3, FastAPI, Uvicorn, SQLAlchemy `>=2.0`, Pydantic, `PyJWT`, `httpx`, Google Gemini SDK (`google-genai`).
- **Fungsi Utama:**
  - **AI Business Consultant (Chatbot BI):** Berbasis data PostgreSQL dengan kuota terkelola (reservasi & refund kuota otomatis bila provider LLM gagal), riwayat percakapan, serta mode `auto` (Gemini API atau fallback analitik PostgreSQL).
  - **Demand Forecasting:** Proyeksi omzet unit dan permintaan per produk dengan dukungan penuh rentang horizon `1..30` hari.
  - **Realokasi Stok & Deteksi Anomali:** Rekomendasi pemindahan stok surplus→defisit antar cabang (memperhitungkan `reserved_qty` dan mengecualikan kategori `jasa`), serta deteksi stok kritis, defisit, dan penurunan penjualan beserta status resolusi.
  - **Analisis Portofolio BCG & Simulasi What-If:** Klasifikasi performa cabang dan simulasi alokasi surplus kas antar unit.
  - **High-Availability Fallback:** Seluruh endpoint `/api/ai/*` di-proxy melalui Core Rust dan otomatis fallback ke implementasi analitik Rust internal apabila service AI tidak dapat dijangkau.

### 3. **Frontend Client (`sistem-multi-usaha/frontend`)**
- **Teknologi:** Flutter 3 (Dart SDK `>=3.0.0`), Provider pattern, Material 3, Responsive Layout (`qr_flutter`, `image_picker`, `flutter_secure_storage`, `intl`).
- **Fungsi Utama:**
  - Tampilan responsif adaptif untuk Web/Desktop (sidebar-based) dan Mobile (drawer-based).
  - Antarmuka Kasir POS lengkap (barang, rental dengan durasi, jasa, diskon tervalidasi `0–100%`, kalkulator bayar, struk, dan dialog pembayaran QRIS dinamis).
  - Konfigurasi QRIS & GoBiz per cabang (paste string QRIS, upload gambar QRIS, login OTP/email GoBiz).
  - Impor CSV produk batch & ekspor CSV laporan keuangan (terlindungi dari *CSV Formula Injection*).
  - Dashboard eksekutif multi-cabang, Modul Gudang (permintaan, opname, transfer), Manajemen Karyawan, serta AI Business Hub.

---

## 🛠 Prasyarat Sistem

Pastikan tools berikut sudah terinstal di sistem Anda:
- **Docker & Docker Compose** (rekomendasi untuk menjalankan stack penuh & integration test PostgreSQL)
- **Rust & Cargo** (v1.75+): https://rustup.rs/
- **Python** (v3.10+): https://www.python.org/
- **Flutter SDK** (v3.22+): https://flutter.dev/
- **PostgreSQL Database** (v16, minimal v14+): https://www.postgresql.org/

---

## 🚀 Panduan Instalasi & Menjalankan

### Cara Cepat (Rekomendasi): Menggunakan Docker Compose

1. Siapkan berkas `.env` di root direktori dengan menyalin template:
   ```bash
   cp .env.example .env
   ```
2. Sesuaikan konfigurasi secret pada `.env` (generate `JWT_SECRET` minimal 32 karakter, `GOBIZ_ENCRYPTION_KEY` terpisah untuk produksi, dan password DB baru):
   ```bash
   # Generate string acak kuat (minimal 32-48 karakter)
   openssl rand -base64 48
   ```
3. Build web frontend jika ingin disajikan langsung oleh Core Backend:
   ```bash
   cd sistem-multi-usaha/frontend && flutter build web --release && cd ../..
   ```
4. Jalankan seluruh service (PostgreSQL 16, Core Backend Rust, AI Backend FastAPI):
   ```bash
   docker compose up -d
   ```
   Untuk deployment produksi dengan Reverse Proxy **Caddy 2** (auto-TLS & blokir `/metrics` publik) atau **Cloudflare Tunnel**, gunakan:
   ```bash
   # Produksi dengan Caddy TLS
   docker compose -f docker-compose.yml -f docker-compose.prod.yml up -d --build

   # Atau melalui Cloudflare Tunnel
   docker compose -f docker-compose.yml -f docker-compose.tunnel.yml up -d --build
   ```
5. Periksa status dan healthcheck kontainer:
   ```bash
   docker compose ps
   ```
   Aplikasi lokal dapat diakses di `http://localhost:8000`.

---

### Variabel Lingkungan Utama (`.env`)

| Variabel | Default / Contoh | Keterangan |
| :--- | :--- | :--- |
| `DATABASE_URL` | `postgresql://usaha_user:...@localhost:5432/usaha_db` | Koneksi PostgreSQL 16 untuk Core Backend & AI Service. |
| `JWT_SECRET` | *(wajib >= 32 karakter)* | Secret penandatanganan token HS256 (harus identik di Core Rust dan AI Python). |
| `GOBIZ_ENCRYPTION_KEY` | *(wajib unik di produksi)* | Kunci enkripsi AES-256-GCM untuk kredensial & token GoBiz (tidak boleh sama dengan `JWT_SECRET` saat `APP_ENV=production`). |
| `MAX_CASHIER_DISCOUNT_PERCENT` | `20` | Batas maksimum persentase diskon transaksi/item untuk role `kasir` (di atas batas ditolak `403 Forbidden`). |
| `AI_SERVICE_URL` | `http://127.0.0.1:8001` | URL internal AI Service FastAPI. Bila kosong/down, Core Rust otomatis memakai fallback internal. |
| `AI_CHAT_MODE` / `GEMINI_API_KEY` | `auto` / *(opsional)* | Mode `auto` memakai Gemini (`GEMINI_MODEL`, default `gemini-3.1-flash-lite`) bila key diisi, atau fallback analitik PostgreSQL. |
| `RESEND_API_KEY` / `SMTP_*` | *(opsional di dev)* | Provider pengiriman email OTP 2FA Owner (Resend API sebagai utama, SMTP `lettre` sebagai fallback). |
| `AUTH_RATE_LIMIT_*` / `TRUST_PROXY_HEADERS` | `50` IP, `10` akun / `900s` | Konfigurasi rate limiter autentikasi & ekstraksi IP di balik reverse proxy. |
| `METRICS_BEARER_TOKEN` | *(opsional)* | Token Bearer untuk mengakses `/metrics` dari luar jaringan internal. |

---

### Cara Manual (Development Per-Service)

#### 1. Persiapan Database PostgreSQL

1. Buat database dan user di PostgreSQL:
   ```bash
   sudo -u postgres psql
   ```
   ```sql
   CREATE DATABASE usaha_db;
   CREATE USER usaha_user WITH ENCRYPTED PASSWORD 'password_rahasia_anda';
   GRANT ALL PRIVILEGES ON DATABASE usaha_db TO usaha_user;
   \c usaha_db
   GRANT ALL ON SCHEMA public TO usaha_user;
   \q
   ```

2. Jalankan skema database lengkap (tabel, view, function, trigger, stored procedure):
   ```bash
   psql -U usaha_user -d usaha_db -h localhost -f sistem-multi-usaha/backend/core/schema_database.sql
   ```

#### 2. Menjalankan Core Backend (Rust)

1. Masuk ke direktori `backend/core`:
   ```bash
   cd sistem-multi-usaha/backend/core
   ```
2. Siapkan berkas `.env` dengan `DATABASE_URL`, `JWT_SECRET` (>= 32 karakter), serta `AI_SERVICE_URL=http://127.0.0.1:8001` (opsional, fallback ke Rust bila kosong).
3. Jalankan server:
   ```bash
   cargo run
   ```
   Server Core Rust akan berjalan di `http://0.0.0.0:8000`.

#### 3. Menjalankan AI Service (Python FastAPI)

1. Masuk ke direktori `backend/ai`:
   ```bash
   cd sistem-multi-usaha/backend/ai
   ```
2. Buat virtual environment dan pasang dependensi:
   ```bash
   python -m venv venv
   source venv/bin/activate
   pip install -r requirements.txt
   ```
3. Konfigurasi file `.env` (nilai `JWT_SECRET` **harus sama** dengan Core Rust agar token login dapat diverifikasi):
   ```env
   DATABASE_URL=postgresql://usaha_user:password_rahasia_anda@localhost:5432/usaha_db
   JWT_SECRET=secret_yang_sama_dengan_core
   CORS_ORIGIN=http://localhost:8000,http://localhost:8001
   PORT=8001
   AI_CHAT_MODE=auto
   GEMINI_API_KEY=
   GEMINI_MODEL=gemini-3.1-flash-lite
   ```
   Isi `GEMINI_API_KEY` sendiri di `.env` lokal (buat di https://aistudio.google.com/apikey); jangan pernah di-commit. Mode `auto` memakai Gemini bila key terisi; jika kosong, chat tetap menjawab dari analitik PostgreSQL. Mode lain: `gemini` (wajib key) dan `disabled`.
   Skema database dikelola oleh Core Rust (`schema_database.sql`), sehingga service AI tidak menjalankan migrasi skema saat start.
4. Jalankan server:
   ```bash
   uvicorn app.main:app --host 0.0.0.0 --port 8001 --reload
   ```
   Dokumentasi OpenAPI Swagger tersedia di `http://localhost:8001/docs`.

5. Endpoint AI (semua membutuhkan header `Authorization: Bearer <token>`):
   - `POST /api/ai/chat` — chatbot BI berbasis data PostgreSQL & Gemini.
   - `GET /api/ai/conversations` & `GET /api/ai/conversations/{id}/messages` — riwayat percakapan AI.
   - `GET /api/ai/forecast/{unit_id}?horizon=7` — proyeksi omzet (`horizon` mendukung penuh `1..30` hari).
   - `GET /api/ai/forecast/{unit_id}/products?horizon=7` — prediksi permintaan per produk (`1..30` hari).
   - `GET /api/ai/reallocation` — rekomendasi realokasi stok surplus→defisit antar cabang.
   - `GET /api/ai/anomali` & `POST /api/ai/anomali/resolve` — deteksi & penyelesaian anomali stok kritis, defisit, serta penurunan penjualan.
   - `GET /api/ai/portfolio` — klasifikasi BCG dan kebijakan alokasi modal.
   - `POST /api/ai/what-if` — simulasi alokasi surplus kas antar unit.

#### 4. Menjalankan Frontend (Flutter)

1. Masuk ke direktori `frontend`:
   ```bash
   cd sistem-multi-usaha/frontend
   ```
2. Ambil semua dependensi package:
   ```bash
   flutter pub get
   ```
3. Jalankan aplikasi pada target pilihan Anda:
   - **Web (Chrome / Edge):** `flutter run -d chrome`
   - **Desktop (Linux/macOS/Windows):** `flutter run -d linux`
   - **Mobile (Emulator / Perangkat Terhubung):** `flutter run`
4. **Build untuk Produksi (Opsional):**
   ```bash
   flutter build web --release
   ```
   Backend Core Rust secara otomatis membaca folder `frontend/build/web` dan menyajikannya di root `http://localhost:8000/`.

---

## 🧪 Pengujian Otomatis (Testing & Quality Assurance)

Seluruh lapisan proyek dilengkapi test suite otomatis (unit test, integration test dengan PostgreSQL 16 ephemeral via Docker, serta widget/provider test Flutter):

1. **Core Backend (Rust — 43 Unit Tests + 20 PostgreSQL Integration Tests):**
   ```bash
   cd sistem-multi-usaha/backend/core
   cargo test
   ```
   > Integration test di `tests/postgres_integration.rs` secara otomatis membuat dan membersihkan kontainer PostgreSQL 16 sementara (*ephemeral*) apabila Docker aktif, mencakup uji konkurensi checkout, QRIS stock hold, batas diskon kasir, shift, refund/void idempoten, transfer stok, impor CSV, RBAC, dan isolasi multi-tenant.

2. **AI & Analytics Service (Python — 27 Tests):**
   ```bash
   cd sistem-multi-usaha/backend/ai
   pytest -v
   ```
   > Mencakup uji keamanan JWT & RBAC, kuota chat 3-fase & refund kuota saat LLM gagal, *custom horizon* `1..30`, filter kategori `jasa` pada deteksi anomali, dan simulasi portofolio.

3. **Frontend Client (Flutter — 113 Tests + Static Analysis):**
   ```bash
   cd sistem-multi-usaha/frontend
   flutter test
   flutter analyze
   ```
   > Jika lingkungan lokal tidak membutuhkan sinkronisasi ulang pub (atau mengalami batasan izin symlink Windows di Linux), jalankan dengan `flutter test --no-pub && flutter analyze --no-pub`.

---

## 📌 Fitur Unggulan

- **Multi-Tenant & Multi-Branch:** Satu akun owner dapat mengelola banyak unit usaha lintas sektor (Retail, F&B, Rental, Jasa) dengan isolasi data tenant & cabang yang ketat.
- **ACID-Compliant POS & QRIS Soft-Hold:** Transaksi kasir divalidasi dengan *Row-Level Lock* PostgreSQL, shift kasir wajib, batas diskon role kasir, serta reservasi stok sementara untuk transaksi QRIS pending guna mencegah *overselling* dan *post-payment stockout*.
- **Smart Warehouse System:** Transfer stok antar cabang dengan reservasi stok (`reserved_qty`) & alur approval berstatus, stok opname tervalidasi, dan deteksi stok kritis akurat (mengecualikan produk jasa).
- **AI Business Insights:** Chatbot konsultan bisnis (Gemini + fallback PostgreSQL/Rust), peramalan omzet & produk `1–30` hari, realokasi stok otomatis, deteksi anomali, serta matriks portofolio BCG & simulasi *What-If*.
- **Audit Logging & Keamanan Produksi:** Pencatatan audit aktivitas sensitif (termasuk transaksi ad-hoc & manajemen karyawan atomik), enkripsi kredensial AES-256-GCM, sanitasi error SQL, dan rate limiter adaptif.

---

## 📊 Operasional, Observability & Panduan Alerting

### Endpoint Kesehatan & Metrik
- `GET /health` — *Liveness probe* ringan proses Rust Core Backend.
- `GET /ready` — *Readiness probe* yang memverifikasi koneksi PostgreSQL (`SELECT 1`) sekaligus keberadaan tabel inti hasil migrasi (`users`, `business_units`, `products`, `transactions`, `audit_logs`).
- `GET /metrics` — Eksposisi metrik berformat Prometheus teks (`ippl_http_requests_total`, `ippl_http_responses_total`, `ippl_http_responses_by_class_total`, `ippl_http_request_duration_seconds`, `ippl_db_errors_total`, `ippl_checkout_failures_total`, `ippl_refund_failures_total`, `ippl_auth_login_failures_total`, `ippl_auth_otp_failures_total`). Akses dibatasi hanya untuk jaringan internal atau menggunakan header `Authorization: Bearer <METRICS_BEARER_TOKEN>`.
- Setiap request dan response dilengkapi header korelasi `x-request-id` yang tercatat otomatis pada `tracing` span tanpa menyertakan password, OTP, JWT, API key, maupun connection string.

### Aturan Alerting Minimum (Produksi)
| Kondisi Insiden | Indikator / Ekspresi Pantau | Ambang Batas (Threshold) | Tindakan Awal |
| :--- | :--- | :--- | :--- |
| **Database Down / Skema Rusak** | `GET /ready != 200` atau kenaikan `increase(ippl_db_errors_total[5m])` | Gagal >= 3 kali beruntun (30 detik) atau `> 0` error koneksi | Periksa container `db` (`docker compose ps`), koneksi pool, dan ruang disk volume PostgreSQL. |
| **Disk Hampir Penuh** | Penggunaan partisi host / volume `postgres_data` & direktori backup | `>= 80%` (Warning), `>= 90%` (Critical) | Bersihkan image/log usang, jalankan rotasi artefak backup, atau perluas kapasitas volume. |
| **Lonjakan HTTP 5xx / Error Rate** | `rate(ippl_http_responses_by_class_total{status_class="5xx"}[5m]) / clamp_min(rate(ippl_http_requests_total[5m]), 1)` | `> 2%` selama 5 menit atau latency p95 `> 1s` | Lacak log menggunakan `x-request-id`, periksa kesehatan `backend-core`, `backend-ai`, dan lock PostgreSQL. |
| **Kegagalan Checkout / Refund** | `increase(ippl_checkout_failures_total[5m])` atau `increase(ippl_refund_failures_total[5m])` | `> 10` kegagalan dalam 5 menit di luar kasus stok habis normal | Cek deadlock/row lock di `inventories` & `transactions`, validasi integritas stored procedure POS. |
| **Container Unhealthy / Restart Loop** | Status `docker inspect --format '{{.State.Health.Status}}'` pada `db`, `backend-core`, `backend-ai`, `caddy` | Status `unhealthy` atau `restart_count > 2` dalam 10 menit | Inspeksi `docker compose logs --tail=100 <service>` dan siapkan rollback ke tag rilis stabil sebelumnya bila terjadi pasca-deploy. |

### Backup Terenkripsi, Target RPO/RTO & Drill Restore Staging
- **Target Pemulihan:**
  - **RPO (*Recovery Point Objective*):** Maksimal **24 jam** untuk jadwal backup harian standar (atau **<= 1 jam** bila cron backup dijalankan per jam + WAL archiving aktif).
  - **RTO (*Recovery Time Objective*):** Maksimal **30 menit** untuk penyediaan ulang kontainer, verifikasi checksum, dekripsi stream, `pg_restore`, dan verifikasi `/ready`.
- **Menjalankan Backup Terenkripsi:**
  ```bash
  POSTGRES_HOST=127.0.0.1 POSTGRES_PORT=5432 \
  POSTGRES_USER=usaha_user POSTGRES_PASSWORD='<password_db>' POSTGRES_DB=usaha_db \
  BACKUP_ENCRYPTION_KEY='<kunci_enkripsi_backup>' BACKUP_DIR=./backups/postgres BACKUP_RETENTION_DAYS=14 \
  ./scripts/backup_postgres.sh
  ```
- **Menjalankan Drill Restore ke Database Staging Terpisah:**
  Skrip `restore_postgres_staging.sh` memiliki *guard* keras yang menolak menulis ke `POSTGRES_DB` utama/produksi tanpa konfirmasi eksplisit, memverifikasi `.sha256`, mendekripsi via *pipe* langsung ke `pg_restore` (tanpa berkas plaintext di disk), dan memvalidasi tabel inti beserta jumlah baris:
  ```bash
  POSTGRES_HOST=127.0.0.1 POSTGRES_PORT=5432 \
  POSTGRES_USER=usaha_user POSTGRES_PASSWORD='<password_db>' POSTGRES_DB=usaha_db \
  STAGING_POSTGRES_DB=usaha_staging_db BACKUP_ENCRYPTION_KEY='<kunci_enkripsi_backup>' \
  ./scripts/restore_postgres_staging.sh --latest
  ```

---

## 📄 Lisensi

Hak Cipta © 2026 Proyek Rekayasa Perangkat Lunak Terpadu (IPPL). Semua hak dilindungi undang-undang.
