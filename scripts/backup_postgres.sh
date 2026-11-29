#!/usr/bin/env bash
set -euo pipefail
umask 077

# ==============================================================================
# PostgreSQL Encrypted Backup Script
# Menggunakan pg_dump (--format=custom, terkompresi) -> enkripsi stream AES-256-CBC
# PBKDF2 tanpa meninggalkan plaintext di disk, disertai checksum SHA-256 & rotasi.
# ==============================================================================

POSTGRES_HOST="${POSTGRES_HOST:-127.0.0.1}"
POSTGRES_PORT="${POSTGRES_PORT:-5432}"
POSTGRES_USER="${POSTGRES_USER:-}"
POSTGRES_PASSWORD="${POSTGRES_PASSWORD:-}"
POSTGRES_DB="${POSTGRES_DB:-}"
BACKUP_ENCRYPTION_KEY="${BACKUP_ENCRYPTION_KEY:-}"
BACKUP_DIR="${BACKUP_DIR:-./backups/postgres}"
BACKUP_RETENTION_DAYS="${BACKUP_RETENTION_DAYS:-14}"

if [[ -z "${POSTGRES_USER}" || -z "${POSTGRES_PASSWORD}" || -z "${POSTGRES_DB}" ]]; then
    echo "ERROR: POSTGRES_USER, POSTGRES_PASSWORD, dan POSTGRES_DB wajib diset di environment." >&2
    exit 1
fi

if [[ -z "${BACKUP_ENCRYPTION_KEY}" || "${#BACKUP_ENCRYPTION_KEY}" -lt 16 ]]; then
    echo "ERROR: BACKUP_ENCRYPTION_KEY wajib diset (minimal 16 karakter)." >&2
    exit 1
fi

if ! [[ "${BACKUP_RETENTION_DAYS}" =~ ^[0-9]+$ ]]; then
    echo "ERROR: BACKUP_RETENTION_DAYS harus berupa angka bulat non-negatif." >&2
    exit 1
fi

for cmd in pg_dump openssl sha256sum find; do
    if ! command -v "${cmd}" >/dev/null 2>&1; then
        echo "ERROR: Utilitas '${cmd}' tidak ditemukan di PATH." >&2
        exit 1
    fi
done

mkdir -p "${BACKUP_DIR}"

TIMESTAMP="$(date -u +%Y%m%dT%H%M%SZ)"
SAFE_DB_NAME="$(printf '%s' "${POSTGRES_DB}" | tr -cd 'a-zA-Z0-9_-')"
FILENAME="${SAFE_DB_NAME}_${TIMESTAMP}.dump.enc"
OUT_PATH="${BACKUP_DIR}/${FILENAME}"
TMP_PATH="${OUT_PATH}.tmp.$$"
SHA_PATH="${OUT_PATH}.sha256"

cleanup_tmp() {
    rm -f "${TMP_PATH}"
}
trap cleanup_tmp EXIT

echo "[INFO] Memulai backup terenkripsi database '${POSTGRES_DB}' pada ${POSTGRES_HOST}:${POSTGRES_PORT}..."

export BACKUP_ENCRYPTION_KEY
PGPASSWORD="${POSTGRES_PASSWORD}" pg_dump \
    --host="${POSTGRES_HOST}" \
    --port="${POSTGRES_PORT}" \
    --username="${POSTGRES_USER}" \
    --dbname="${POSTGRES_DB}" \
    --format=custom \
    --compress=6 \
    --no-owner \
    --no-privileges \
    | openssl enc -aes-256-cbc -pbkdf2 -iter 100000 -salt \
        -pass env:BACKUP_ENCRYPTION_KEY \
        -out "${TMP_PATH}"

if [[ ! -s "${TMP_PATH}" ]]; then
    echo "ERROR: Berkas hasil backup kosong atau gagal dibuat." >&2
    exit 1
fi

mv "${TMP_PATH}" "${OUT_PATH}"
(
    cd "${BACKUP_DIR}"
    sha256sum "${FILENAME}" > "${FILENAME}.sha256"
)

echo "[INFO] Backup selesai: ${OUT_PATH}"
echo "[INFO] Checksum SHA-256 tersimpan: ${SHA_PATH}"

echo "[INFO] Menjalankan rotasi retensi (> ${BACKUP_RETENTION_DAYS} hari)..."
find "${BACKUP_DIR}" -maxdepth 1 -type f \
    \( -name "*.dump.enc" -o -name "*.dump.enc.sha256" \) \
    -mtime "+${BACKUP_RETENTION_DAYS}" -delete

echo "[OK] Proses backup dan rotasi selesai dengan sukses."
