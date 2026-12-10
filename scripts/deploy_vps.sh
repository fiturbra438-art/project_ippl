#!/usr/bin/env bash
set -euo pipefail

# ==============================================================================
# MultiUsaha VPS Deploy & Operations Script
# Mempermudah update Web, Backend Rust/Python, cek status, log, & backup DB VPS
# tanpa pernah menimpa .env khusus VPS atau menghapus volume PostgreSQL.
# ==============================================================================

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
FRONTEND_DIR="${ROOT_DIR}/sistem-multi-usaha/frontend"

VPS_HOST="${VPS_HOST:-163.52.135.12}"
VPS_PORT="${VPS_PORT:-12117}"
VPS_USER="${VPS_USER:-root}"
VPS_DIR="${VPS_DIR:-/opt/multi-usaha}"
APP_URL="${APP_URL:-https://multi-usaha.my.id}"
BACKEND_URL="${BACKEND_URL:-${APP_URL}/api}"

SSH_OPTS=(-p "${VPS_PORT}" -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=6)
RSYNC_SSH="ssh -p ${VPS_PORT} -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=6"
SSH_TARGET="${VPS_USER}@${VPS_HOST}"
COMPOSE_CMD="docker compose -f docker-compose.yml -f docker-compose.tunnel.yml"

usage() {
    cat <<EOF
Penggunaan: ./scripts/deploy_vps.sh <perintah>

Perintah tersedia:
  web              Build Flutter Web & sync ke VPS (tanpa restart container)
  backend          Sync kode & rebuild backend-core + backend-ai di VPS
  core             Sync kode & rebuild hanya backend-core (Rust) di VPS
  ai               Sync kode & rebuild hanya backend-ai (Python) di VPS
  all              Build Flutter Web + sync + rebuild backend-core & backend-ai
  apk              Build ulang Android Release APK (MultiUsaha-v1.0.0-release.apk)
  status           Cek status container, RAM/Disk VPS, & endpoint /ready
  logs [service]   Lihat 50 baris log terakhir (default: backend-core)
  backup           Unduh backup database PostgreSQL terbaru dari VPS ke ./backups/vps/

Override opsional via env: VPS_HOST, VPS_PORT, VPS_USER, VPS_DIR, APP_URL
EOF
}

bump_web_cache_buster() {
    local index_html="${FRONTEND_DIR}/web/index.html"
    local stamp
    stamp="$(date +%Y%m%d-%H%M)"
    if grep -q 'flutter_bootstrap\.js?v=' "${index_html}"; then
        sed -i -E "s/flutter_bootstrap\.js\?v=[^\"]+/flutter_bootstrap.js?v=${stamp}/" "${index_html}"
        echo "[INFO] Cache-buster web diperbarui ke v=${stamp}"
    fi
}

build_web() {
    echo "[1/2] Membangun Flutter Web release (${BACKEND_URL})..."
    bump_web_cache_buster
    (
        cd "${FRONTEND_DIR}"
        flutter build web --release --dart-define="BACKEND_URL=${BACKEND_URL}"
    )
}

sync_web() {
    echo "[2/2] Mengirim build/web ke ${SSH_TARGET}:${VPS_DIR}..."
    rsync -avz --delete -e "${RSYNC_SSH}" \
        "${FRONTEND_DIR}/build/web/" \
        "${SSH_TARGET}:${VPS_DIR}/sistem-multi-usaha/frontend/build/web/"
}

sync_repo() {
    echo "[INFO] Menyinkronkan kode repo ke VPS (.env VPS dilindungi)..."
    rsync -avz -e "${RSYNC_SSH}" \
        --exclude '.env' \
        --exclude 'target' \
        --exclude 'venv' \
        --exclude '.git' \
        --exclude 'backups' \
        --exclude 'sistem-multi-usaha/frontend/build/app' \
        "${ROOT_DIR}/" "${SSH_TARGET}:${VPS_DIR}/"
}

rebuild_services() {
    local services="$1"
    echo "[INFO] Rebuild & restart layanan di VPS: ${services}..."
    ssh "${SSH_OPTS[@]}" "${SSH_TARGET}" \
        "cd '${VPS_DIR}' && ${COMPOSE_CMD} up -d --build ${services}"
}

verify_live() {
    echo "[INFO] Memverifikasi endpoint produksi ${APP_URL}..."
    local ready_code metrics_code
    ready_code="$(curl -sS -m 10 -o /dev/null -w '%{http_code}' "${APP_URL}/ready" || echo "000")"
    metrics_code="$(curl -sS -m 10 -o /dev/null -w '%{http_code}' "${APP_URL}/metrics" || echo "000")"
    echo "  - ${APP_URL}/ready   -> HTTP ${ready_code}"
    echo "  - ${APP_URL}/metrics -> HTTP ${metrics_code}"
    if [[ "${ready_code}" != "200" ]]; then
        echo "[ERROR] Endpoint /ready belum HTTP 200. Cek log dengan: ./scripts/deploy_vps.sh logs backend-core" >&2
        exit 1
    fi
    echo "[OK] Deploy selesai dan server sehat!"
}

cmd_status() {
    echo "=== Status Container & Resource VPS (${VPS_HOST}) ==="
    ssh "${SSH_OPTS[@]}" "${SSH_TARGET}" \
        'docker ps --format "table {{.Names}}\t{{.Status}}" && echo "" && free -h | head -n 2 && df -h / | tail -n 1'
    echo ""
    verify_live
}

cmd_logs() {
    local svc="${1:-backend-core}"
    local container
    case "${svc}" in
        core|backend-core) container="usaha_backend_core" ;;
        ai|backend-ai) container="usaha_backend_ai" ;;
        db|postgres) container="usaha_postgres" ;;
        tunnel|cloudflared) container="usaha_cloudflared_tunnel" ;;
        *) container="${svc}" ;;
    esac
    ssh "${SSH_OPTS[@]}" "${SSH_TARGET}" "docker logs --tail 50 '${container}'"
}

cmd_backup() {
    local out_dir="${ROOT_DIR}/backups/vps"
    local stamp out_file
    mkdir -p "${out_dir}"
    stamp="$(date +%Y%m%d_%H%M%S)"
    out_file="${out_dir}/multi_usaha_${stamp}.dump"
    echo "[INFO] Mengambil backup PostgreSQL dari VPS..."
    ssh "${SSH_OPTS[@]}" "${SSH_TARGET}" \
        'docker exec usaha_postgres sh -c '\''pg_dump -U "$POSTGRES_USER" -d "$POSTGRES_DB" --format=custom --no-owner --no-privileges'\''' \
        > "${out_file}"
    chmod 600 "${out_file}"
    echo "[OK] Backup tersimpan di: ${out_file} ($(du -h "${out_file}" | cut -f1))"
}

cmd_apk() {
    local host_uid host_gid apk_dir
    host_uid="$(id -u)"
    host_gid="$(id -g)"
    apk_dir="${FRONTEND_DIR}/build/app/outputs/flutter-apk"
    echo "[INFO] Membangun Android Release APK (${BACKEND_URL}) via Docker..."
    docker run --rm \
        -v "${FRONTEND_DIR}:/app" \
        -w /app \
        ghcr.io/cirruslabs/flutter:stable \
        bash -lc "flutter pub get && flutter build apk --release --dart-define=BACKEND_URL=${BACKEND_URL} && cp build/app/outputs/flutter-apk/app-release.apk build/app/outputs/flutter-apk/MultiUsaha-v1.0.0-release.apk && chown -R ${host_uid}:${host_gid} build/app .dart_tool"
    echo "[OK] APK Release siap:"
    ls -lh "${apk_dir}/MultiUsaha-v1.0.0-release.apk"
    sha256sum "${apk_dir}/MultiUsaha-v1.0.0-release.apk"
}

ACTION="${1:-}"
case "${ACTION}" in
    web)
        build_web
        sync_web
        verify_live
        ;;
    backend)
        sync_repo
        rebuild_services "backend-core backend-ai"
        verify_live
        ;;
    core)
        sync_repo
        rebuild_services "backend-core"
        verify_live
        ;;
    ai)
        sync_repo
        rebuild_services "backend-ai"
        verify_live
        ;;
    all)
        build_web
        sync_repo
        rebuild_services "backend-core backend-ai"
        verify_live
        ;;
    apk)
        cmd_apk
        ;;
    status)
        cmd_status
        ;;
    logs)
        cmd_logs "${2:-backend-core}"
        ;;
    backup)
        cmd_backup
        ;;
    *)
        usage
        exit 1
        ;;
esac
