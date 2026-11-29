#!/usr/bin/env bash
set -euo pipefail
umask 077

# ==============================================================================
# PostgreSQL Encrypted Restore Script (Khusus Staging / Drill Pemulihan)
# Dilengkapi guard keras anti-produksi, verifikasi SHA-256, dekripsi via pipe
# langsung ke pg_restore (tanpa file plaintext di disk), & validasi pasca-restore.
# ==============================================================================

BACKUP_DIR="${BACKUP_DIR:-./backups/postgres}"
INPUT_ARG="${1:-${BACKUP_FILE:-}}"

if [[ "${INPUT_ARG}" == "--latest" ]]; then
    BACKUP_FILE="$(ls -1t "${BACKUP_DIR}"/*.dump.enc 2>/dev/null | head -n 1 || true)"
else
    BACKUP_FILE="${INPUT_ARG}"
fi

if [[ -z "${BACKUP_FILE}" || ! -f "${BACKUP_FILE}" ]]; then
    echo "ERROR: Berkas backup tidak ditemukan. Gunakan: $0 <path/file.dump.enc | --latest>" >&2
    exit 1
fi

SHA_FILE="${BACKUP_FILE}.sha256"
if [[ ! -f "${SHA_FILE}" ]]; then
    echo "ERROR: Berkas checksum '${SHA_FILE}' tidak ditemukan." >&2
    exit 1
fi

STAGING_POSTGRES_HOST="${STAGING_POSTGRES_HOST:-${POSTGRES_HOST:-127.0.0.1}}"
STAGING_POSTGRES_PORT="${STAGING_POSTGRES_PORT:-${POSTGRES_PORT:-5432}}"
STAGING_POSTGRES_USER="${STAGING_POSTGRES_USER:-${POSTGRES_USER:-}}"
STAGING_POSTGRES_PASSWORD="${STAGING_POSTGRES_PASSWORD:-${POSTGRES_PASSWORD:-}}"
STAGING_POSTGRES_DB="${STAGING_POSTGRES_DB:-}"
PROD_DB_REF="${POSTGRES_DB:-}"
BACKUP_ENCRYPTION_KEY="${BACKUP_ENCRYPTION_KEY:-}"

if [[ -z "${STAGING_POSTGRES_USER}" || -z "${STAGING_POSTGRES_PASSWORD}" ]]; then
    echo "ERROR: STAGING_POSTGRES_USER dan STAGING_POSTGRES_PASSWORD (atau POSTGRES_USER/POSTGRES_PASSWORD) wajib diset." >&2
    exit 1
fi

if [[ -z "${STAGING_POSTGRES_DB}" ]]; then
    echo "ERROR: STAGING_POSTGRES_DB wajib diset secara eksplisit (misal: usaha_staging_db)." >&2
    exit 1
fi

if [[ -z "${BACKUP_ENCRYPTION_KEY}" ]]; then
    echo "ERROR: BACKUP_ENCRYPTION_KEY wajib diset untuk mendekripsi backup." >&2
    exit 1
fi

# Guard keras 1: Dilarang keras me-restore ke database yang sama dengan POSTGRES_DB utama/produksi
if [[ -n "${PROD_DB_REF}" && "${STAGING_POSTGRES_DB}" == "${PROD_DB_REF}" ]]; then
    echo "FATAL GUARD: Target STAGING_POSTGRES_DB ('${STAGING_POSTGRES_DB}') sama dengan POSTGRES_DB ('${PROD_DB_REF}')! Restore dibatalkan." >&2
    exit 1
fi

# Guard keras 2: Tolak nama DB yang menyerupai produksi/utama kecuali ada konfirmasi eksplisit
LOWER_TARGET="$(printf '%s' "${STAGING_POSTGRES_DB}" | tr '[:upper:]' '[:lower:]')"
if [[ "${LOWER_TARGET}" == "usaha_db" || "${LOWER_TARGET}" == *"prod"* || "${LOWER_TARGET}" == *"utama"* || "${LOWER_TARGET}" == *"live"* || "${LOWER_TARGET}" == *"master"* ]]; then
    if [[ "${CONFIRM_RESTORE_NON_STAGING:-}" != "SAYA_KONFIRMASI_RESTORE_TARGET_INI" ]]; then
        echo "FATAL GUARD: Nama database target ('${STAGING_POSTGRES_DB}') terindikasi produksi/utama." >&2
        echo "Gunakan database khusus staging (misal 'usaha_staging_db'), atau set CONFIRM_RESTORE_NON_STAGING=SAYA_KONFIRMASI_RESTORE_TARGET_INI bila benar-benar disengaja." >&2
        exit 1
    fi
fi

for cmd in openssl sha256sum pg_restore psql; do
    if ! command -v "${cmd}" >/dev/null 2>&1; then
        echo "ERROR: Utilitas '${cmd}' tidak ditemukan di PATH." >&2
        exit 1
    fi
done

echo "[INFO] Memverifikasi integritas checksum SHA-256..."
(
    cd "$(dirname "${BACKUP_FILE}")"
    sha256sum --check "$(basename "${SHA_FILE}")"
)

echo "[INFO] Memastikan database staging '${STAGING_POSTGRES_DB}' tersedia..."
DB_EXISTS="$(PGPASSWORD="${STAGING_POSTGRES_PASSWORD}" psql \
    --host="${STAGING_POSTGRES_HOST}" \
    --port="${STAGING_POSTGRES_PORT}" \
    --username="${STAGING_POSTGRES_USER}" \
    --dbname="postgres" \
    --tuples-only --no-align \
    --set=target_db="${STAGING_POSTGRES_DB}" \
    <<< "SELECT 1 FROM pg_database WHERE datname = :'target_db';" | tr -d '[:space:]' || true)"

if [[ "${DB_EXISTS}" != "1" ]]; then
    SAFE_IDENT="${STAGING_POSTGRES_DB//\"/\"\"}"
    PGPASSWORD="${STAGING_POSTGRES_PASSWORD}" psql \
        --host="${STAGING_POSTGRES_HOST}" \
        --port="${STAGING_POSTGRES_PORT}" \
        --username="${STAGING_POSTGRES_USER}" \
        --dbname="postgres" \
        --set=ON_ERROR_STOP=on \
        --command="CREATE DATABASE \"${SAFE_IDENT}\";" >/dev/null
fi

echo "[INFO] Mendekripsi stream backup langsung ke pg_restore pada '${STAGING_POSTGRES_DB}'..."
export BACKUP_ENCRYPTION_KEY
openssl enc -d -aes-256-cbc -pbkdf2 -iter 100000 \
    -pass env:BACKUP_ENCRYPTION_KEY \
    -in "${BACKUP_FILE}" \
    | pg_restore \
        --clean \
        --if-exists \
        --no-owner \
        --no-privileges \
        -f - \
    | sed '/^SET transaction_timeout =/d' \
    | PGPASSWORD="${STAGING_POSTGRES_PASSWORD}" psql \
        --host="${STAGING_POSTGRES_HOST}" \
        --port="${STAGING_POSTGRES_PORT}" \
        --username="${STAGING_POSTGRES_USER}" \
        --dbname="${STAGING_POSTGRES_DB}" \
        --set=ON_ERROR_STOP=on \
        --quiet >/dev/null

echo "[INFO] Memvalidasi kesehatan skema inti pada '${STAGING_POSTGRES_DB}'..."
SCHEMA_HEALTH="$(PGPASSWORD="${STAGING_POSTGRES_PASSWORD}" psql \
    --host="${STAGING_POSTGRES_HOST}" \
    --port="${STAGING_POSTGRES_PORT}" \
    --username="${STAGING_POSTGRES_USER}" \
    --dbname="${STAGING_POSTGRES_DB}" \
    --tuples-only --no-align \
    --command="SELECT (
        to_regclass('public.users') IS NOT NULL
        AND to_regclass('public.business_units') IS NOT NULL
        AND to_regclass('public.products') IS NOT NULL
        AND to_regclass('public.inventories') IS NOT NULL
        AND to_regclass('public.transactions') IS NOT NULL
        AND to_regclass('public.audit_logs') IS NOT NULL
    );")"

if [[ "${SCHEMA_HEALTH}" != "t" ]]; then
    echo "ERROR: Validasi skema gagal; satu atau lebih tabel inti tidak ditemukan pasca-restore!" >&2
    exit 1
fi

echo "[INFO] Ringkasan jumlah baris tabel utama pasca-restore:"
PGPASSWORD="${STAGING_POSTGRES_PASSWORD}" psql \
    --host="${STAGING_POSTGRES_HOST}" \
    --port="${STAGING_POSTGRES_PORT}" \
    --username="${STAGING_POSTGRES_USER}" \
    --dbname="${STAGING_POSTGRES_DB}" \
    --no-psqlrc \
    --command="SELECT 'users' AS tabel, COUNT(*) AS jumlah_baris FROM users
               UNION ALL SELECT 'business_units', COUNT(*) FROM business_units
               UNION ALL SELECT 'products', COUNT(*) FROM products
               UNION ALL SELECT 'inventories', COUNT(*) FROM inventories
               UNION ALL SELECT 'transactions', COUNT(*) FROM transactions
               UNION ALL SELECT 'transaction_items', COUNT(*) FROM transaction_items
               UNION ALL SELECT 'audit_logs', COUNT(*) FROM audit_logs;"

echo "[OK] Restore ke database staging '${STAGING_POSTGRES_DB}' dan validasi kesehatan berhasil."
