# Sistem Manajemen Multi-Usaha (Multi-Business Management System)

Aplikasi terintegrasi untuk mengelola berbagai cabang dan unit usaha (multi-tenant/multi-branch) dengan dukungan POS (Point of Sale), manajemen inventaris & pergudangan terpadu, analitik portofolio keuangan, serta fitur kecerdasan buatan (AI Assistant & Forecasting).

---

## 🏗 Arsitektur Sistem

Proyek ini dibangun menggunakan arsitektur monorepo modular:

```text
IPPL/
├── sistem-multi-usaha/
│   ├── backend/
│   │   ├── core/       # High-performance Core Backend (Rust - Axum, Tokio, SQLx)
│   │   └── ai/         # AI Microservice & Data Analytics (Python - FastAPI, SQLAlchemy)
│   └── frontend/       # Responsive Multiplatform UI (Flutter - Web, Desktop & Mobile)
```

### 1. **Core Backend (`backend/core`)**
- **Teknologi:** Rust (Axum, Tokio, SQLx, Tower-HTTP, Rust-Decimal, JWT, Bcrypt).
- **Fungsi Utama:**
  - Autentikasi Pengguna & Karyawan (RBAC & multi-tier: Free, Pro, Enterprise).
  - Manajemen Cabang / Unit Usaha multi-sektor (Retail, F&B, Jasa).
  - Manajemen Produk, Multi-gudang, Stok Opname, dan Transfer Antar-Gudang.
  - Modul POS (Point of Sale) lengkap dengan manajemen shift kasir (buka/tutup shift).
  - Transaksi otomatis dengan penanganan *concurrency/row-level lock* (`FOR UPDATE`) di level PostgreSQL.
  - Laporan keuangan, ringkasan dashboard, dan audit log aktivitas.
  - Serving langsung Flutter Web build sebagai fallback web app.

### 2. **AI & Analytics Service (`backend/ai`)**
- **Teknologi:** Python 3 (FastAPI, SQLAlchemy, Alembic, Pydantic).
- **Fungsi Utama:**
  - AI Assistant / Chatbot untuk wawasan operasional bisnis.
  - Prediksi penjualan dan peramalan kebutuhan stok (*Forecasting*).
  - Deteksi anomali penjualan dan analitik matriks performa portofolio bisnis.

### 3. **Frontend Client (`frontend`)**
- **Teknologi:** Flutter 3 (Provider pattern, Material 3, Responsive Layout).
- **Fungsi Utama:**
  - Tampilan responsif adaptif untuk Web/Desktop (sidebar-based) dan Mobile (drawer-based).
  - POS Cashier Interface dengan integrasi kalkulator bayar & struk.
  - Dashboard eksekutif multi-cabang (omzet, tren, perbandingan performa unit).
  - Modul Gudang: Permintaan stok, stok opname, dan approval transfer stok.
  - AI Business Hub: AI Chat Consultant, Demand Forecasting, dan Deteksi Anomali.

---

## 🛠 Prasyarat Sistem

Pastikan tools berikut sudah terinstal di sistem Anda:
- **Rust & Cargo** (v1.75+): [https://rustup.rs/](https://rustup.rs/)
- **Python** (v3.10+): [https://www.python.org/](https://www.python.org/)
- **Flutter SDK** (v3.22+): [https://flutter.dev/](https://flutter.dev/)
- **PostgreSQL Database** (v14+): [https://www.postgresql.org/](https://www.postgresql.org/)

---

## 🚀 Panduan Instalasi & Menjalankan

### Cara Cepat (Rekomendasi): Menggunakan Docker Compose

1. Siapkan berkas `.env` di root direktori dengan menyalin template:
   ```bash
   cp .env.example .env
   ```
2. Sesuaikan konfigurasi secret pada `.env` (generate `JWT_SECRET` yang kuat dan password DB baru):
   ```bash
   # Generate string acak kuat (minimal 32-48 karakter)
   openssl rand -base64 48
   ```
3. Build web frontend jika ingin disajikan langsung oleh core backend:
   ```bash
   cd sistem-multi-usaha/frontend && flutter build web --release && cd ../..
   ```
4. Jalankan seluruh service (Database, Core Backend Rust, AI Backend FastAPI):
   ```bash
   docker compose up -d
   ```
5. Periksa status dan healthcheck kontainer:
   ```bash
   docker compose ps
   ```
   Aplikasi dapat diakses di `http://localhost:8000`.

---

### Cara Manual (Development Per-Service)

### 1. Persiapan Database PostgreSQL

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

2. Jalankan skema database lengkap (tabel, view, function, trigger, dan sample data):
   ```bash
   psql -U usaha_user -d usaha_db -h localhost -f sistem-multi-usaha/backend/core/schema_database.sql
   ```

---

### 2. Menjalankan Core Backend (Rust)

1. Masuk ke direktori `backend/core`:
   ```bash
   cd sistem-multi-usaha/backend/core
   ```

2. Buat berkas konfigurasi `.env` dari template:
   ```bash
   cp .env.example .env
   ```
   Pastikan mengatur `JWT_SECRET` dengan string acak aman (minimal 32 karakter, misalnya hasil dari `openssl rand -base64 32`).
   Tambahkan `AI_SERVICE_URL=http://127.0.0.1:8001` agar seluruh endpoint `/api/ai/*` diteruskan ke Python AI service (jika kosong, Core memakai implementasi AI internal Rust sebagai fallback).

3. Jalankan server:
   ```bash
   cargo run
   ```
   Server Core Rust akan berjalan di `http://0.0.0.0:8000`.

---

### 3. Menjalankan AI Service (Python FastAPI)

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
   Isi `GEMINI_API_KEY` sendiri di `.env` lokal (buat di https://aistudio.google.com/apikey); jangan dikirim ke chat atau di-commit. Mode `auto` memakai Gemini bila key terisi; jika kosong, chat tetap menjawab dari analitik PostgreSQL. Mode lain: `gemini` (wajib key) dan `disabled`.
   Skema database dikelola oleh Core Rust (`schema_database.sql`), jadi service AI tidak menjalankan Alembic/init DB saat start.

4. Jalankan server:
   ```bash
   uvicorn app.main:app --host 0.0.0.0 --port 8001 --reload
   ```
   Dokumentasi OpenAPI Swagger tersedia di `http://localhost:8001/docs`.

   Dengan `AI_SERVICE_URL` aktif di Core Rust, frontend tetap memanggil `http://localhost:8000/api/ai/*`; Core akan mem-proxy request ke service AI dan otomatis fallback ke implementasi Rust bila service AI tidak dapat dijangkau.

5. Endpoint AI (semua membutuhkan header `Authorization: Bearer <token>`):
   - `POST /api/ai/chat` — chatbot berbasis data PostgreSQL.
   - `GET /api/ai/forecast/{unit_id}?horizon=7` — proyeksi omzet 7/30 hari.
   - `GET /api/ai/forecast/{unit_id}/products?horizon=7` — prediksi permintaan per produk.
   - `GET /api/ai/reallocation` — rekomendasi realokasi stok antar cabang.
   - `GET /api/ai/anomali` — deteksi stok kritis, defisit, dan penurunan penjualan.
   - `GET /api/ai/portfolio` — klasifikasi BCG dan kebijakan alokasi modal.
   - `POST /api/ai/what-if` — simulasi alokasi surplus kas antar unit.

---

### 4. Menjalankan Frontend (Flutter)

1. Masuk ke direktori `frontend`:
   ```bash
   cd sistem-multi-usaha/frontend
   ```

2. Ambil semua dependensi package:
   ```bash
   flutter pub get
   ```

3. Jalankan aplikasi pada target pilihan Anda:
   - **Web (Chrome / Edge):**
     ```bash
     flutter run -d chrome
     ```
   - **Desktop (Linux/macOS/Windows):**
     ```bash
     flutter run -d linux
     ```
   - **Mobile (Emulator / Perangkat Terhubung):**
     ```bash
     flutter run
     ```

4. **Build untuk Produksi (Opsional):**
   Jika ingin menyajikan Web Flutter langsung melalui backend Rust:
   ```bash
   flutter build web --release
   ```
   Backend Core Rust secara otomatis membaca folder `frontend/build/web` dan menyajikannya di root `http://localhost:8000/`.

---

## 📌 Fitur Unggulan

- **Multi-Tenant & Multi-Branch:** Satu akun owner dapat mengelola tanpa batas unit toko/restoran/jasa.
- **ACID-Compliant POS Engine:** Transaksi kasir divalidasi dengan Row-Level Lock PostgreSQL untuk mencegah *overselling* atau *race condition* stok.
- **Smart Warehouse System:** Transfer stok antar cabang dengan alur verifikasi approval, stok opname, dan pengingat stok kritis otomatis.
- **AI Business Insights:** Analisis sentimen performa, rekomendasi otomatis restok, dan peramalan tren omzet.
- **Audit Logging:** Riwayat pelacakan modifikasi data dan aktivitas operasional untuk akuntabilitas.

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
