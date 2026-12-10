use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::Local;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::{
    accessible_unit_ids, ensure_roles, ensure_unit_access, ensure_unit_access_with_executor,
};
use crate::models::{
    Claims, PermintaanStokModel, StatusPermintaanStok, StatusTransfer, StokOpnameModel,
    TransferStokModel,
};
use crate::schemas::{
    ApiResponse, CreatePermintaanStokRequest, CreateStokOpnameRequest, CreateTransferStokRequest,
    UpdateStatusPermintaanRequest, UpdateStatusTransferRequest,
};
use crate::state::AppState;

#[derive(sqlx::FromRow)]
struct TransferRow {
    id: i32,
    unit_asal_id: i32,
    unit_tujuan_id: i32,
    jumlah: i32,
    tanggal: chrono::NaiveDateTime,
    nama_unit_asal: String,
    nama_unit_tujuan: String,
    nama_produk: String,
    produk_id: i32,
    status: String,
    waktu_terima: Option<chrono::NaiveDateTime>,
    pemohon: Option<String>,
    disetujui_oleh: Option<String>,
    waktu_persetujuan: Option<chrono::NaiveDateTime>,
    dikirim_oleh: Option<String>,
    waktu_pengiriman: Option<chrono::NaiveDateTime>,
    diterima_oleh: Option<String>,
    alasan_penolakan: Option<String>,
    dibatalkan_oleh: Option<String>,
    waktu_pembatalan: Option<chrono::NaiveDateTime>,
}

fn valid_transfer_transition(current: &str, next: &str) -> bool {
    matches!(
        (current, next),
        ("pending", "disetujui" | "ditolak" | "dibatalkan")
            | ("disetujui", "dikirim" | "ditolak" | "dibatalkan")
            | ("dikirim", "diterima")
    )
}

fn transfer_stock_available(stock: i32, reserved: i32, requested: i32) -> bool {
    requested > 0 && reserved >= 0 && stock >= reserved && stock - reserved >= requested
}

fn transfer_role_allowed(role: &str) -> bool {
    ["owner", "manager", "kepala_gudang"].contains(&role)
}

// ==================== 1. PERMINTAAN STOK ====================

#[derive(Debug, Deserialize)]
pub struct PermintaanStokQuery {
    pub unit_id: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct PermintaanStokRow {
    id: i32,
    owner_id: i32,
    unit_id: i32,
    product_id: Option<i32>,
    nama_unit: String,
    pemohon: String,
    nama_produk: String,
    jumlah_diminta: i32,
    alasan: Option<String>,
    waktu_pengajuan: chrono::NaiveDateTime,
    status: String,
    diproses_oleh: Option<String>,
    waktu_diproses: Option<chrono::NaiveDateTime>,
}

fn map_status_permintaan(raw: &str) -> StatusPermintaanStok {
    match raw {
        "disetujui" => StatusPermintaanStok::Disetujui,
        "ditolak" => StatusPermintaanStok::Ditolak,
        "selesai" => StatusPermintaanStok::Selesai,
        _ => StatusPermintaanStok::Pending,
    }
}

fn restock_approval_role_allowed(role: &str) -> bool {
    ["owner", "kepala_gudang"].contains(&role)
}

pub async fn list_permintaan_stok(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(q): Query<PermintaanStokQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let unit_ids = match accessible_unit_ids(&state, &claims).await {
        Ok(ids) => ids,
        Err(response) => return response.into_response(),
    };
    let filtered_units: Vec<i32> = match q.unit_id {
        Some(uid) if uid > 0 => {
            if !unit_ids.contains(&(uid as i32)) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::<Vec<PermintaanStokModel>> {
                        status: "error".to_string(),
                        message: "Anda tidak memiliki akses ke unit usaha ini.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            vec![uid as i32]
        }
        _ => unit_ids,
    };

    let rows = sqlx::query_as::<_, PermintaanStokRow>(
        "SELECT id, owner_id, unit_id, product_id, nama_unit, pemohon, nama_produk,
                jumlah_diminta, alasan, waktu_pengajuan, status, diproses_oleh, waktu_diproses
         FROM stock_requests
         WHERE owner_id = $1 AND unit_id = ANY($2)
         ORDER BY id DESC",
    )
    .bind(owner_id as i32)
    .bind(&filtered_units)
    .fetch_all(&state.db)
    .await;

    let hasil: Vec<PermintaanStokModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| PermintaanStokModel {
                id: r.id as i64,
                owner_id: r.owner_id as i64,
                unit_id: r.unit_id as i64,
                product_id: r.product_id.map(|p| p as i64),
                nama_unit: r.nama_unit,
                pemohon: r.pemohon,
                nama_produk: r.nama_produk,
                jumlah_diminta: r.jumlah_diminta,
                alasan: r.alasan.unwrap_or_default(),
                waktu_pengajuan: r.waktu_pengajuan.format("%Y-%m-%d %H:%M").to_string(),
                status: map_status_permintaan(&r.status),
                diproses_oleh: r.diproses_oleh,
                waktu_diproses: r
                    .waktu_diproses
                    .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<PermintaanStokModel>> {
            status: "success".to_string(),
            message: format!(
                "Berhasil mengambil {} pengajuan permintaan stok dari PostgreSQL.",
                hasil.len()
            ),
            data: Some(hasil),
        }),
    )
        .into_response()
}

pub async fn create_permintaan_stok(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreatePermintaanStokRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager", "kepala_gudang", "kasir"]) {
        return err;
    }
    if payload.jumlah_diminta <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: "Jumlah stok yang diminta harus lebih besar dari nol.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let owner_id = claims.owner_id;
    let pemohon = claims.sub.clone();
    if let Err(response) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return response.into_response();
    }

    let unit_valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM business_units WHERE id = $1 AND owner_id = $2)",
    )
    .bind(payload.unit_id as i32)
    .bind(owner_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    if !unit_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: "Unit usaha bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    // Resolve tautan produk di inventori unit agar saat disetujui stok langsung bertambah akurat
    let (resolved_product_id, resolved_nama_produk): (Option<i32>, String) =
        if let Some(pid) = payload.product_id.filter(|&id| id > 0) {
            let found: Option<(i32, String, Option<String>)> = sqlx::query_as(
                "SELECT p.id, p.nama, p.kategori
                 FROM products p
                 JOIN inventories i ON i.product_id = p.id
                 WHERE p.id = $1 AND p.owner_id = $2 AND i.unit_id = $3
                 LIMIT 1",
            )
            .bind(pid as i32)
            .bind(owner_id as i32)
            .bind(payload.unit_id as i32)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None);

            match found {
                Some((id, nama, kategori)) => {
                    if kategori
                        .as_deref()
                        .unwrap_or("")
                        .eq_ignore_ascii_case("jasa")
                    {
                        return (
                            StatusCode::BAD_REQUEST,
                            Json(ApiResponse::<PermintaanStokModel> {
                                status: "error".to_string(),
                                message:
                                    "Item bertipe jasa tidak memerlukan permintaan tambah stok."
                                        .to_string(),
                                data: None,
                            }),
                        )
                            .into_response();
                    }
                    (Some(id), nama)
                }
                None => {
                    return (
                        StatusCode::NOT_FOUND,
                        Json(ApiResponse::<PermintaanStokModel> {
                            status: "error".to_string(),
                            message: "Produk tidak ditemukan pada unit usaha ini.".to_string(),
                            data: None,
                        }),
                    )
                        .into_response();
                }
            }
        } else {
            let trimmed = payload.nama_produk.trim();
            if trimmed.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<PermintaanStokModel> {
                        status: "error".to_string(),
                        message: "Nama produk wajib diisi.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            let by_name: Option<(i32, String)> = sqlx::query_as(
                "SELECT p.id, p.nama
                 FROM products p
                 JOIN inventories i ON i.product_id = p.id
                 WHERE p.owner_id = $1 AND i.unit_id = $2
                   AND LOWER(p.nama) = LOWER($3)
                   AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'
                 LIMIT 1",
            )
            .bind(owner_id as i32)
            .bind(payload.unit_id as i32)
            .bind(trimmed)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None);
            match by_name {
                Some((id, nama)) => (Some(id), nama),
                None => (None, trimmed.to_string()),
            }
        };

    // Ambil nama unit
    let nama_unit: String = sqlx::query_scalar("SELECT nama FROM business_units WHERE id = $1")
        .bind(payload.unit_id as i32)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "Unit Usaha".to_string());

    let row: Result<(i32,), sqlx::Error> = sqlx::query_as(
        "INSERT INTO stock_requests (owner_id, unit_id, product_id, nama_unit, pemohon, nama_produk, jumlah_diminta, alasan, waktu_pengajuan, status)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, now(), 'pending')
         RETURNING id",
    )
    .bind(owner_id as i32)
    .bind(payload.unit_id as i32)
    .bind(resolved_product_id)
    .bind(&nama_unit)
    .bind(&pemohon)
    .bind(&resolved_nama_produk)
    .bind(payload.jumlah_diminta)
    .bind(&payload.alasan)
    .fetch_one(&state.db)
    .await;

    match row {
        Ok(r) => {
            let new_permintaan = PermintaanStokModel {
                id: r.0 as i64,
                owner_id,
                unit_id: payload.unit_id,
                product_id: resolved_product_id.map(|p| p as i64),
                nama_unit,
                pemohon,
                nama_produk: resolved_nama_produk,
                jumlah_diminta: payload.jumlah_diminta,
                alasan: payload.alasan,
                waktu_pengajuan: Local::now().format("%Y-%m-%d %H:%M").to_string(),
                status: StatusPermintaanStok::Pending,
                diproses_oleh: None,
                waktu_diproses: None,
            };

            (
                StatusCode::CREATED,
                Json(ApiResponse::<PermintaanStokModel> {
                    status: "success".to_string(),
                    message:
                        "Pengajuan permintaan stok tersimpan permanen dan menunggu persetujuan Owner / Kepala Gudang."
                            .to_string(),
                    data: Some(new_permintaan),
                }),
            )
                .into_response()
        }
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal menyimpan permintaan stok unit #{}: {}", payload.unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<PermintaanStokModel> {
                    status: "error".to_string(),
                    message: "Gagal menyimpan pengajuan permintaan stok.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

pub async fn update_status_permintaan(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateStatusPermintaanRequest>,
) -> impl IntoResponse {
    if !restock_approval_role_allowed(&claims.role) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message:
                    "Hanya Owner atau Kepala Gudang yang berwenang menyetujui atau menolak permintaan restok."
                        .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if payload.status == StatusPermintaanStok::Pending {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: "Status tujuan permintaan stok harus 'disetujui' atau 'ditolak'."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi update_status_permintaan #{}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<PermintaanStokModel> {
                    status: "error".to_string(),
                    message: "Gagal memproses permintaan stok.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let req_row: Option<PermintaanStokRow> = match sqlx::query_as(
        "SELECT id, owner_id, unit_id, product_id, nama_unit, pemohon, nama_produk,
                jumlah_diminta, alasan, waktu_pengajuan, status, diproses_oleh, waktu_diproses
         FROM stock_requests
         WHERE id = $1 AND owner_id = $2
         FOR UPDATE",
    )
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal membaca permintaan stok #{}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<PermintaanStokModel> {
                    status: "error".to_string(),
                    message: "Gagal membaca data permintaan stok.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let Some(req) = req_row else {
        let _ = tx.rollback().await;
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: "Permintaan stok tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if let Err(err_resp) =
        ensure_unit_access_with_executor(&mut *tx, &state.metrics, &claims, req.unit_id as i64)
            .await
    {
        let _ = tx.rollback().await;
        return err_resp.into_response();
    }

    if req.status != "pending" {
        let _ = tx.rollback().await;
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: format!(
                    "Permintaan stok #{} sudah diproses sebelumnya (status: {}).",
                    id, req.status
                ),
                data: None,
            }),
        )
            .into_response();
    }

    let approver_name: String = sqlx::query_scalar("SELECT nama FROM users WHERE id = $1")
        .bind(claims.user_id as i32)
        .fetch_optional(&mut *tx)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| claims.sub.clone());

    let is_approve = matches!(
        payload.status,
        StatusPermintaanStok::Disetujui | StatusPermintaanStok::Selesai
    );
    let next_status_str = if is_approve { "disetujui" } else { "ditolak" };
    let mut final_product_id = req.product_id;
    let mut new_stock_qty: Option<i32> = None;

    if is_approve {
        // Cari inventori produk target pada unit ini (prioritas product_id, fallback nama produk)
        let inv_target: Option<(i32, i32, String)> = if let Some(pid) = req.product_id {
            sqlx::query_as(
                "SELECT i.id, p.id, p.nama
                 FROM inventories i
                 JOIN products p ON p.id = i.product_id
                 WHERE p.id = $1 AND p.owner_id = $2 AND i.unit_id = $3
                 FOR UPDATE OF i",
            )
            .bind(pid)
            .bind(claims.owner_id as i32)
            .bind(req.unit_id)
            .fetch_optional(&mut *tx)
            .await
            .unwrap_or(None)
        } else {
            sqlx::query_as(
                "SELECT i.id, p.id, p.nama
                 FROM inventories i
                 JOIN products p ON p.id = i.product_id
                 WHERE p.owner_id = $1 AND i.unit_id = $2
                   AND LOWER(p.nama) = LOWER($3)
                   AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'
                 ORDER BY p.id ASC
                 LIMIT 1
                 FOR UPDATE OF i",
            )
            .bind(claims.owner_id as i32)
            .bind(req.unit_id)
            .bind(&req.nama_produk)
            .fetch_optional(&mut *tx)
            .await
            .unwrap_or(None)
        };

        let Some((inventory_id, resolved_pid, _product_nama)) = inv_target else {
            let _ = tx.rollback().await;
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<PermintaanStokModel> {
                    status: "error".to_string(),
                    message: format!(
                        "Produk '{}' tidak ditemukan pada inventori unit {}, sehingga restok otomatis gagal.",
                        req.nama_produk, req.nama_unit
                    ),
                    data: None,
                }),
            )
                .into_response();
        };

        final_product_id = Some(resolved_pid);

        // 1. Tambah stok fisik secara atomik di tabel inventories
        let updated_qty: Result<i32, sqlx::Error> = sqlx::query_scalar(
            "UPDATE inventories SET qty = qty + $1 WHERE id = $2 RETURNING qty",
        )
        .bind(req.jumlah_diminta)
        .bind(inventory_id)
        .fetch_one(&mut *tx)
        .await;

        let stok_terbaru = match updated_qty {
            Ok(q) => q,
            Err(e) => {
                let _ = tx.rollback().await;
                state.metrics.inc_db_error();
                tracing::error!("Gagal memperbarui stok inventori permintaan #{}: {}", id, e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<PermintaanStokModel> {
                        status: "error".to_string(),
                        message: "Gagal memperbarui stok inventori.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        };
        new_stock_qty = Some(stok_terbaru);

        // 2. Catat riwayat mutasi stok masuk di stock_movements
        if let Err(e) = sqlx::query(
            "INSERT INTO stock_movements (
                 inventory_id, tipe, qty, tanggal, unit_asal_id, unit_tujuan_id,
                 dicatat_oleh, status, waktu_terima, diterima_oleh, created_at
             )
             VALUES ($1, 'masuk', $2, now(), NULL, $3, $4, 'diterima', now(), $4, now())",
        )
        .bind(inventory_id)
        .bind(req.jumlah_diminta)
        .bind(req.unit_id)
        .bind(claims.user_id as i32)
        .execute(&mut *tx)
        .await
        {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal mencatat riwayat mutasi masuk permintaan #{}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<PermintaanStokModel> {
                    status: "error".to_string(),
                    message: "Gagal mencatat riwayat mutasi stok masuk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    // 3. Perbarui status permintaan stok & catat siapa yang memproses
    if let Err(e) = sqlx::query(
        "UPDATE stock_requests
         SET status = $1,
             product_id = COALESCE(product_id, $2),
             diproses_oleh = $3,
             waktu_diproses = now()
         WHERE id = $4 AND owner_id = $5",
    )
    .bind(next_status_str)
    .bind(final_product_id)
    .bind(&approver_name)
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .execute(&mut *tx)
    .await
    {
        let _ = tx.rollback().await;
        state.metrics.inc_db_error();
        tracing::error!("Gagal memperbarui status permintaan stok #{}: {}", id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: "Gagal memperbarui status permintaan stok.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    // 4. Catat audit log
    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail)
         VALUES ($1, $2, $3, $4, 'Gudang', $5, $6)",
    )
    .bind(claims.owner_id as i32)
    .bind(&claims.sub)
    .bind(&claims.role)
    .bind(if is_approve {
        "Setujui restok otomatis"
    } else {
        "Tolak permintaan stok"
    })
    .bind(format!("Permintaan Stok #{id}"))
    .bind(if let Some(stok_now) = new_stock_qty {
        format!(
            "Produk '{}' unit '{}' +{} unit (stok sekarang: {})",
            req.nama_produk, req.nama_unit, req.jumlah_diminta, stok_now
        )
    } else {
        format!(
            "Permintaan '{}' unit '{}' ({} unit) ditolak",
            req.nama_produk, req.nama_unit, req.jumlah_diminta
        )
    })
    .execute(&mut *tx)
    .await;

    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit persetujuan restok #{}: {}", id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<PermintaanStokModel> {
                status: "error".to_string(),
                message: "Gagal menyelesaikan pemrosesan permintaan stok.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let now_str = Local::now().format("%Y-%m-%d %H:%M").to_string();
    let updated_model = PermintaanStokModel {
        id: req.id as i64,
        owner_id: req.owner_id as i64,
        unit_id: req.unit_id as i64,
        product_id: final_product_id.map(|p| p as i64),
        nama_unit: req.nama_unit.clone(),
        pemohon: req.pemohon.clone(),
        nama_produk: req.nama_produk.clone(),
        jumlah_diminta: req.jumlah_diminta,
        alasan: req.alasan.unwrap_or_default(),
        waktu_pengajuan: req.waktu_pengajuan.format("%Y-%m-%d %H:%M").to_string(),
        status: map_status_permintaan(next_status_str),
        diproses_oleh: Some(approver_name),
        waktu_diproses: Some(now_str),
    };

    let msg = if let Some(stok_now) = new_stock_qty {
        format!(
            "Permintaan restok #{} disetujui. Stok '{}' otomatis bertambah +{} (stok sekarang: {}).",
            id, req.nama_produk, req.jumlah_diminta, stok_now
        )
    } else {
        format!("Permintaan stok #{} telah ditolak.", id)
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<PermintaanStokModel> {
            status: "success".to_string(),
            message: msg,
            data: Some(updated_model),
        }),
    )
        .into_response()
}

// ==================== 2. STOK OPNAME ====================

pub async fn list_stok_opname(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(q): Query<PermintaanStokQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let unit_ids = match accessible_unit_ids(&state, &claims).await {
        Ok(ids) => ids,
        Err(response) => return response.into_response(),
    };
    let filtered_units: Vec<i32> = match q.unit_id {
        Some(uid) if uid > 0 => {
            if !unit_ids.contains(&(uid as i32)) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::<Vec<StokOpnameModel>> {
                        status: "error".to_string(),
                        message: "Anda tidak memiliki akses ke unit usaha ini.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            vec![uid as i32]
        }
        _ => unit_ids,
    };

    let rows = sqlx::query_as::<_, (i32, i32, i32, Option<i32>, String, String, i32, i32, i32, Option<String>, chrono::NaiveDate)>(
        "SELECT id, owner_id, unit_id, product_id, nama_unit, nama_produk, stok_sistem, stok_fisik, selisih, alasan, tanggal
         FROM stock_opnames
         WHERE owner_id = $1 AND unit_id = ANY($2)
         ORDER BY id DESC"
    )
    .bind(owner_id as i32)
    .bind(&filtered_units)
    .fetch_all(&state.db)
    .await;

    let hasil: Vec<StokOpnameModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| StokOpnameModel {
                id: r.0 as i64,
                owner_id: r.1 as i64,
                unit_id: r.2 as i64,
                product_id: r.3.unwrap_or(0) as i64,
                nama_unit: r.4,
                nama_produk: r.5,
                stok_sistem: r.6,
                stok_fisik: r.7,
                selisih: r.8,
                alasan: r.9.unwrap_or_default(),
                tanggal: r.10.to_string(),
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<StokOpnameModel>> {
            status: "success".to_string(),
            message: format!("Berhasil mengambil {} catatan stok opname.", hasil.len()),
            data: Some(hasil),
        }),
    )
        .into_response()
}

pub async fn create_stok_opname(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreateStokOpnameRequest>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    if !["owner", "manager", "kepala_gudang"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<StokOpnameModel> {
                status: "error".to_string(),
                message: "Role tidak boleh mencatat stok opname.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if let Err(response) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return response.into_response();
    }

    let unit_valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM business_units WHERE id = $1 AND owner_id = $2)",
    )
    .bind(payload.unit_id as i32)
    .bind(owner_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    if !unit_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<StokOpnameModel> {
                status: "error".to_string(),
                message: "Unit usaha bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if payload.stok_fisik < 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<StokOpnameModel> {
                status: "error".to_string(),
                message: "Stok fisik tidak boleh bernilai negatif.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    // Ambil nama unit
    let nama_unit: String = sqlx::query_scalar("SELECT nama FROM business_units WHERE id = $1")
        .bind(payload.unit_id as i32)
        .fetch_optional(&state.db)
        .await
        .ok()
        .flatten()
        .unwrap_or_else(|| "Unit Usaha".to_string());

    let product_info: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT p.nama, p.kategori FROM products p JOIN inventories i ON i.product_id = p.id WHERE p.id = $1 AND p.owner_id = $2 AND i.unit_id = $3",
    )
    .bind(payload.product_id as i32)
    .bind(owner_id as i32)
    .bind(payload.unit_id as i32)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();
    let (product_name, product_kategori) = match product_info {
        Some(info) => info,
        None => {
            return (
                StatusCode::NOT_FOUND,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "error".to_string(),
                    message: "Produk tidak ditemukan pada unit.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    };
    if product_kategori
        .as_deref()
        .unwrap_or("")
        .eq_ignore_ascii_case("jasa")
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<StokOpnameModel> {
                status: "error".to_string(),
                message: "Item bertipe jasa tidak memerlukan stok opname.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi stok opname: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "error".to_string(),
                    message: "Gagal memproses stok opname.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let inv_row: Option<(i32, i32)> = match sqlx::query_as(
        "SELECT qty, reserved_qty
         FROM inventories
         WHERE unit_id = $1 AND product_id = $2
         FOR UPDATE",
    )
    .bind(payload.unit_id as i32)
    .bind(payload.product_id as i32)
    .fetch_optional(&mut *tx)
    .await
    {
        Ok(row) => row,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengunci inventori untuk opname: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "error".to_string(),
                    message: "Gagal memeriksa stok inventori.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let Some((stok_sistem, reserved_qty)) = inv_row else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<StokOpnameModel> {
                status: "error".to_string(),
                message: "Inventori produk tidak ditemukan pada unit.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if payload.stok_fisik < reserved_qty {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<StokOpnameModel> {
                status: "error".to_string(),
                message: format!(
                    "Stok fisik ({}) tidak boleh lebih kecil dari stok yang sedang direservasi transfer ({}).",
                    payload.stok_fisik, reserved_qty
                ),
                data: None,
            }),
        )
            .into_response();
    }

    let selisih = payload.stok_fisik - stok_sistem;

    let update_result = sqlx::query(
        "UPDATE inventories
         SET qty = $1
         WHERE unit_id = $2 AND product_id = $3 AND $1 >= reserved_qty",
    )
    .bind(payload.stok_fisik)
    .bind(payload.unit_id as i32)
    .bind(payload.product_id as i32)
    .execute(&mut *tx)
    .await;
    match update_result {
        Ok(res) if res.rows_affected() == 1 => {}
        Ok(_) => {
            return (
                StatusCode::CONFLICT,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "error".to_string(),
                    message: "Stok fisik bentrok dengan reservasi transfer aktif.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memperbarui stok opname: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui stok inventori.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    // Catat ke tabel `stock_opnames` dalam transaksi yang sama
    let row: Result<(i32,), sqlx::Error> = sqlx::query_as(
        "INSERT INTO stock_opnames (owner_id, unit_id, product_id, nama_unit, nama_produk, stok_sistem, stok_fisik, selisih, alasan, tanggal)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, CURRENT_DATE)
         RETURNING id"
    )
    .bind(owner_id as i32)
    .bind(payload.unit_id as i32)
    .bind(payload.product_id as i32)
    .bind(&nama_unit)
    .bind(&product_name)
    .bind(stok_sistem)
    .bind(payload.stok_fisik)
    .bind(selisih)
    .bind(&payload.alasan)
    .fetch_one(&mut *tx)
    .await;

    match row {
        Ok(r) => {
            if let Err(e) = tx.commit().await {
                state.metrics.inc_db_error();
                tracing::error!("Gagal commit transaksi stok opname: {}", e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<StokOpnameModel> {
                        status: "error".to_string(),
                        message: "Gagal menyelesaikan penyimpanan stok opname.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            let new_opname = StokOpnameModel {
                id: r.0 as i64,
                owner_id,
                unit_id: payload.unit_id,
                product_id: payload.product_id,
                nama_unit,
                nama_produk: product_name,
                stok_sistem,
                stok_fisik: payload.stok_fisik,
                selisih,
                alasan: payload.alasan,
                tanggal: Local::now().format("%Y-%m-%d").to_string(),
            };

            (
                StatusCode::CREATED,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "success".to_string(),
                    message: "Rekonsiliasi stok opname berhasil disimpan dan stok sistem telah diperbarui di PostgreSQL.".to_string(),
                    data: Some(new_opname),
                }),
            ).into_response()
        }
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal menyimpan opname: {}", e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<StokOpnameModel> {
                    status: "error".to_string(),
                    message: "Gagal menyimpan rekonsiliasi stok opname.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// ==================== 3. TRANSFER STOK & DIREKTORI GUDANG ====================

#[derive(Debug, Deserialize)]
pub struct TransferQuery {
    pub unit_id: Option<i64>,
}

#[derive(Debug, serde::Serialize)]
pub struct TransferUnitOption {
    pub id: i64,
    pub nama: String,
    pub jenis_usaha: String,
    pub lokasi: String,
}

#[derive(Debug, serde::Serialize)]
pub struct UnitTransferProduct {
    pub id: i64,
    pub unit_id: i64,
    pub nama: String,
    pub sku: String,
    pub stok: i32,
    pub reserved_qty: i32,
    pub stok_tersedia: i32,
    pub satuan: String,
}

#[derive(Debug, serde::Serialize)]
pub struct MutasiStokItem {
    pub id: i64,
    pub jenis: String,
    pub nama_produk: String,
    pub jumlah: i32,
    pub sumber_tujuan: String,
    pub tanggal: String,
}

/// Daftar seluruh unit usaha milik bisnis yang sama (metadata direktori tanpa data keuangan)
/// agar cabang dengan akses 1 unit tetap dapat memilih unit mitra saat mengirim/meminta transfer stok.
pub async fn list_transfer_units(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    if let Err(response) = ensure_roles(&claims, &["owner", "manager", "kepala_gudang"]) {
        return response.into_response();
    }

    let rows: Vec<(i32, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, nama, jenis_usaha, lokasi
         FROM business_units
         WHERE owner_id = $1 AND status = TRUE
         ORDER BY id ASC",
    )
    .bind(claims.owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let units: Vec<TransferUnitOption> = rows
        .into_iter()
        .map(|(id, nama, jenis_usaha, lokasi)| TransferUnitOption {
            id: id as i64,
            nama,
            jenis_usaha,
            lokasi: lokasi.unwrap_or_default(),
        })
        .collect();

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<TransferUnitOption>> {
            status: "success".to_string(),
            message: format!("Berhasil memuat {} unit mitra transfer.", units.len()),
            data: Some(units),
        }),
    )
        .into_response()
}

/// Katalog stok tersedia (non-jasa) pada unit sumber milik bisnis yang sama untuk form permintaan/pengiriman transfer.
pub async fn list_unit_transfer_products(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(q): Query<TransferQuery>,
) -> impl IntoResponse {
    if let Err(response) = ensure_roles(&claims, &["owner", "manager", "kepala_gudang"]) {
        return response.into_response();
    }
    let Some(uid) = q.unit_id.filter(|&id| id > 0) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<Vec<UnitTransferProduct>> {
                status: "error".to_string(),
                message: "Parameter unit_id wajib diisi.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    let unit_owned: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM business_units WHERE id = $1 AND owner_id = $2)",
    )
    .bind(uid as i32)
    .bind(claims.owner_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);
    if !unit_owned {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<Vec<UnitTransferProduct>> {
                status: "error".to_string(),
                message: "Unit usaha sumber bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let rows: Vec<(i32, i32, String, String, i32, i32, Option<String>)> = sqlx::query_as(
        "SELECT p.id, i.unit_id, p.nama, p.sku, i.qty, i.reserved_qty, p.satuan
         FROM inventories i
         JOIN products p ON p.id = i.product_id
         WHERE p.owner_id = $1 AND i.unit_id = $2
           AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'
         ORDER BY p.nama ASC, p.id ASC",
    )
    .bind(claims.owner_id as i32)
    .bind(uid as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let items: Vec<UnitTransferProduct> = rows
        .into_iter()
        .map(|(id, unit_id, nama, sku, qty, reserved, satuan)| {
            let stok_tersedia = (qty - reserved).max(0);
            UnitTransferProduct {
                id: id as i64,
                unit_id: unit_id as i64,
                nama,
                sku,
                stok: qty,
                reserved_qty: reserved,
                stok_tersedia,
                satuan: satuan.unwrap_or_else(|| "pcs".to_string()),
            }
        })
        .collect();

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<UnitTransferProduct>> {
            status: "success".to_string(),
            message: format!("Berhasil memuat {} produk tersedia untuk transfer.", items.len()),
            data: Some(items),
        }),
    )
        .into_response()
}

/// Riwayat mutasi stok masuk/keluar nyata dari tabel stock_movements (restok, transfer keluar/masuk, koreksi).
pub async fn list_mutasi_stok(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(q): Query<TransferQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let unit_ids = match accessible_unit_ids(&state, &claims).await {
        Ok(ids) => ids,
        Err(response) => return response.into_response(),
    };
    let filtered_units: Vec<i32> = match q.unit_id {
        Some(uid) if uid > 0 => {
            if !unit_ids.contains(&(uid as i32)) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::<Vec<MutasiStokItem>> {
                        status: "error".to_string(),
                        message: "Anda tidak memiliki akses ke unit usaha ini.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            vec![uid as i32]
        }
        _ => unit_ids,
    };

    #[derive(sqlx::FromRow)]
    struct MutasiRow {
        id: i32,
        tipe: String,
        qty: i32,
        tanggal: chrono::NaiveDateTime,
        status: String,
        unit_asal_id: Option<i32>,
        unit_tujuan_id: Option<i32>,
        nama_unit_asal: Option<String>,
        nama_unit_tujuan: Option<String>,
        nama_produk: String,
    }

    let rows = sqlx::query_as::<_, MutasiRow>(
        "SELECT sm.id, sm.tipe, sm.qty, COALESCE(sm.waktu_terima, sm.waktu_pengiriman, sm.tanggal) AS tanggal,
                sm.status, sm.unit_asal_id, sm.unit_tujuan_id,
                ua.nama AS nama_unit_asal, ut.nama AS nama_unit_tujuan, p.nama AS nama_produk
         FROM stock_movements sm
         JOIN inventories inv ON sm.inventory_id = inv.id
         JOIN products p ON inv.product_id = p.id
         LEFT JOIN business_units ua ON sm.unit_asal_id = ua.id
         LEFT JOIN business_units ut ON sm.unit_tujuan_id = ut.id
         WHERE p.owner_id = $1
           AND (
             (sm.tipe IN ('masuk', 'keluar') AND inv.unit_id = ANY($2))
             OR (sm.tipe = 'transfer' AND sm.status IN ('dikirim', 'diterima')
                 AND (sm.unit_asal_id = ANY($2) OR sm.unit_tujuan_id = ANY($2)))
           )
         ORDER BY sm.id DESC
         LIMIT 100",
    )
    .bind(owner_id as i32)
    .bind(&filtered_units)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut hasil = Vec::new();
    for r in rows {
        let tanggal_str = r.tanggal.format("%Y-%m-%d %H:%M").to_string();
        match r.tipe.as_str() {
            "masuk" => {
                let tujuan = r.nama_unit_tujuan.unwrap_or_else(|| "Gudang Unit".to_string());
                hasil.push(MutasiStokItem {
                    id: r.id as i64,
                    jenis: "MASUK".to_string(),
                    nama_produk: r.nama_produk,
                    jumlah: r.qty,
                    sumber_tujuan: format!("Restok / Penambahan ke {tujuan}"),
                    tanggal: tanggal_str,
                });
            }
            "keluar" => {
                let asal = r.nama_unit_asal.unwrap_or_else(|| "Gudang Unit".to_string());
                hasil.push(MutasiStokItem {
                    id: r.id as i64,
                    jenis: "KELUAR".to_string(),
                    nama_produk: r.nama_produk,
                    jumlah: r.qty,
                    sumber_tujuan: format!("Pengeluaran dari {asal}"),
                    tanggal: tanggal_str,
                });
            }
            "transfer" => {
                let asal_nama = r.nama_unit_asal.unwrap_or_else(|| "Unit Asal".to_string());
                let tujuan_nama = r.nama_unit_tujuan.unwrap_or_else(|| "Unit Tujuan".to_string());
                let asal_match = r.unit_asal_id.is_some_and(|u| filtered_units.contains(&u));
                let tujuan_match = r.unit_tujuan_id.is_some_and(|u| filtered_units.contains(&u));
                if asal_match {
                    hasil.push(MutasiStokItem {
                        id: r.id as i64,
                        jenis: "KELUAR".to_string(),
                        nama_produk: r.nama_produk.clone(),
                        jumlah: r.qty,
                        sumber_tujuan: format!("Transfer ke {tujuan_nama} ({})", r.status),
                        tanggal: tanggal_str.clone(),
                    });
                }
                if tujuan_match && r.status == "diterima" {
                    hasil.push(MutasiStokItem {
                        id: r.id as i64,
                        jenis: "MASUK".to_string(),
                        nama_produk: r.nama_produk,
                        jumlah: r.qty,
                        sumber_tujuan: format!("Transfer diterima dari {asal_nama}"),
                        tanggal: tanggal_str,
                    });
                }
            }
            _ => {}
        }
    }

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<MutasiStokItem>> {
            status: "success".to_string(),
            message: format!("Berhasil memuat {} riwayat mutasi stok.", hasil.len()),
            data: Some(hasil),
        }),
    )
        .into_response()
}

pub async fn list_transfer_stok(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(q): Query<TransferQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let unit_ids = match accessible_unit_ids(&state, &claims).await {
        Ok(ids) => ids,
        Err(response) => return response.into_response(),
    };
    let filtered_units: Vec<i32> = match q.unit_id {
        Some(uid) if uid > 0 => {
            if !unit_ids.contains(&(uid as i32)) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::<Vec<TransferStokModel>> {
                        status: "error".to_string(),
                        message: "Anda tidak memiliki akses ke unit usaha ini.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            vec![uid as i32]
        }
        _ => unit_ids,
    };

    let rows = sqlx::query_as::<_, TransferRow>(
        "SELECT sm.id, sm.unit_asal_id, sm.unit_tujuan_id, sm.qty AS jumlah, sm.tanggal,
                ua.nama AS nama_unit_asal, ut.nama AS nama_unit_tujuan,
                p.nama AS nama_produk, p.id AS produk_id, sm.status, sm.waktu_terima,
                pemohon.nama AS pemohon, approver.nama AS disetujui_oleh, sm.waktu_persetujuan,
                sender.nama AS dikirim_oleh, sm.waktu_pengiriman,
                receiver.nama AS diterima_oleh, sm.alasan_penolakan,
                canceller.nama AS dibatalkan_oleh, sm.waktu_pembatalan
         FROM stock_movements sm
         JOIN business_units ua ON sm.unit_asal_id = ua.id
         JOIN business_units ut ON sm.unit_tujuan_id = ut.id
         JOIN inventories inv ON sm.inventory_id = inv.id
         JOIN products p ON inv.product_id = p.id
         LEFT JOIN users pemohon ON sm.diminta_oleh = pemohon.id
         LEFT JOIN users approver ON sm.disetujui_oleh = approver.id
         LEFT JOIN users sender ON sm.dikirim_oleh = sender.id
         LEFT JOIN users receiver ON sm.diterima_oleh = receiver.id
         LEFT JOIN users canceller ON sm.dibatalkan_oleh = canceller.id
         WHERE sm.tipe = 'transfer'
           AND ua.owner_id = $1 AND ut.owner_id = $1
           AND (sm.unit_asal_id = ANY($2) OR sm.unit_tujuan_id = ANY($2))
         ORDER BY sm.id DESC",
    )
    .bind(owner_id as i32)
    .bind(&filtered_units)
    .fetch_all(&state.db)
    .await;

    let rows = match rows {
        Ok(rows) => rows,
        Err(error) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memuat daftar transfer stok: {}", error);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<Vec<TransferStokModel>> {
                    status: "error".to_string(),
                    message: "Gagal mengambil data transfer stok.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let hasil: Vec<TransferStokModel> = rows
        .into_iter()
        .map(|r| TransferStokModel {
            id: r.id as i64,
            owner_id,
            unit_asal_id: r.unit_asal_id as i64,
            nama_unit_asal: r.nama_unit_asal,
            unit_tujuan_id: r.unit_tujuan_id as i64,
            nama_unit_tujuan: r.nama_unit_tujuan,
            produk_id: r.produk_id as i64,
            nama_produk: r.nama_produk,
            jumlah: r.jumlah,
            waktu_kirim: r.tanggal.format("%Y-%m-%d %H:%M").to_string(),
            waktu_terima: r
                .waktu_terima
                .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            pemohon: r.pemohon,
            disetujui_oleh: r.disetujui_oleh,
            waktu_persetujuan: r
                .waktu_persetujuan
                .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            dikirim_oleh: r.dikirim_oleh,
            waktu_pengiriman: r
                .waktu_pengiriman
                .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            diterima_oleh: r.diterima_oleh,
            alasan_penolakan: r.alasan_penolakan,
            dibatalkan_oleh: r.dibatalkan_oleh,
            waktu_pembatalan: r
                .waktu_pembatalan
                .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            status: match r.status.as_str() {
                "disetujui" => StatusTransfer::Disetujui,
                "dikirim" => StatusTransfer::Dikirim,
                "diterima" => StatusTransfer::Diterima,
                "ditolak" => StatusTransfer::Ditolak,
                "dibatalkan" => StatusTransfer::Dibatalkan,
                _ => StatusTransfer::Pending,
            },
        })
        .collect();

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<TransferStokModel>> {
            status: "success".to_string(),
            message: format!(
                "Berhasil mengambil {} mutasi transfer stok dari database.",
                hasil.len()
            ),
            data: Some(hasil),
        }),
    )
        .into_response()
}

pub async fn create_transfer_stok(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreateTransferStokRequest>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let user_id = claims.user_id;
    if let Err(response) = ensure_roles(&claims, &["owner", "manager", "kepala_gudang"]) {
        return response.into_response();
    }
    // Pemohon transfer wajib memiliki akses ke salah satu pihak:
    // - Unit Asal (mengirim stok keluar ke cabang lain), ATAU
    // - Unit Tujuan (meminta stok masuk dari cabang/gudang lain milik bisnis yang sama).
    let has_asal = ensure_unit_access(&state, &claims, payload.unit_asal_id)
        .await
        .is_ok();
    let has_tujuan = ensure_unit_access(&state, &claims, payload.unit_tujuan_id)
        .await
        .is_ok();
    if !has_asal && !has_tujuan {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<TransferStokModel> {
                status: "error".to_string(),
                message: "Anda harus memiliki akses ke unit asal atau unit tujuan transfer."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if payload.unit_asal_id == payload.unit_tujuan_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<TransferStokModel> {
                status: "error".to_string(),
                message: "Unit asal dan unit tujuan transfer tidak boleh sama.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if payload.jumlah <= 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<TransferStokModel> {
                status: "error".to_string(),
                message: "Jumlah transfer harus lebih besar dari 0.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let result: Result<(i32, String, String, String), (StatusCode, String)> = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        let source = sqlx::query_as::<_, (i32, i32, i32, String, Option<String>, String, String)>(
            "SELECT i.id, i.qty, i.reserved_qty, p.nama, p.kategori, ua.nama, ut.nama
             FROM inventories i
             JOIN products p ON p.id = i.product_id
             JOIN business_units ua ON ua.id = i.unit_id
             JOIN business_units ut ON ut.id = $4
             WHERE p.id = $1 AND p.owner_id = $2 AND ua.id = $3
               AND ua.owner_id = $2 AND ut.owner_id = $2
             FOR UPDATE OF i",
        )
        .bind(payload.produk_id as i32)
        .bind(owner_id as i32)
        .bind(payload.unit_asal_id as i32)
        .bind(payload.unit_tujuan_id as i32)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        let Some((
            inventory_id,
            qty,
            reserved_qty,
            product_name,
            product_kategori,
            source_name,
            target_name,
        )) = source
        else {
            return Err((
                StatusCode::FORBIDDEN,
                "Produk tidak ditemukan di unit asal atau unit transfer tidak valid.".to_string(),
            ));
        };
        if product_kategori
            .as_deref()
            .unwrap_or("")
            .eq_ignore_ascii_case("jasa")
        {
            return Err((
                StatusCode::BAD_REQUEST,
                "Item bertipe jasa tidak dapat ditransfer antar-unit.".to_string(),
            ));
        }
        if !transfer_stock_available(qty, reserved_qty, payload.jumlah) {
            let available = (qty - reserved_qty).max(0);
            return Err((
                StatusCode::CONFLICT,
                format!(
                    "Stok tersedia di {} tidak mencukupi (tersedia: {}, diminta: {}).",
                    source_name, available, payload.jumlah
                ),
            ));
        }
        let duplicate: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM stock_movements
             WHERE inventory_id = $1 AND unit_tujuan_id = $2 AND qty = $3
               AND tipe = 'transfer' AND status IN ('pending', 'disetujui', 'dikirim'))",
        )
        .bind(inventory_id)
        .bind(payload.unit_tujuan_id as i32)
        .bind(payload.jumlah)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        if duplicate {
            return Err((
                StatusCode::CONFLICT,
                "Permintaan transfer identik masih diproses.".to_string(),
            ));
        }

        let movement_id: i32 = sqlx::query_scalar(
            "INSERT INTO stock_movements
             (inventory_id, tipe, qty, tanggal, unit_asal_id, unit_tujuan_id,
              dicatat_oleh, diminta_oleh, status, created_at)
             VALUES ($1, 'transfer', $2, now(), $3, $4, $5, $5, 'pending', now())
             RETURNING id",
        )
        .bind(inventory_id)
        .bind(payload.jumlah)
        .bind(payload.unit_asal_id as i32)
        .bind(payload.unit_tujuan_id as i32)
        .bind(user_id as i32)
        .fetch_one(&mut *tx)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        sqlx::query(
            "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail)
             VALUES ($1, $2, $3, 'Mengajukan transfer stok', 'Gudang', $4, $5)",
        )
        .bind(owner_id as i32)
        .bind(&claims.sub)
        .bind(&claims.role)
        .bind(format!("Transfer #{movement_id}"))
        .bind(format!(
            "{} unit {} dari {} ke {}",
            payload.jumlah, product_name, source_name, target_name
        ))
        .execute(&mut *tx)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        tx.commit()
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        Ok((movement_id, product_name, source_name, target_name))
    }
    .await;

    match result {
        Ok((id, product, source, target)) => (
            StatusCode::CREATED,
            Json(ApiResponse::<TransferStokModel> {
                status: "success".to_string(),
                message: "Transfer tercatat dengan status pending; stok belum berubah.".to_string(),
                data: Some(TransferStokModel {
                    id: id as i64,
                    owner_id,
                    unit_asal_id: payload.unit_asal_id,
                    nama_unit_asal: source,
                    unit_tujuan_id: payload.unit_tujuan_id,
                    nama_unit_tujuan: target,
                    produk_id: payload.produk_id,
                    nama_produk: product,
                    jumlah: payload.jumlah,
                    waktu_kirim: Local::now().format("%Y-%m-%d %H:%M").to_string(),
                    waktu_terima: None,
                    pemohon: Some(claims.sub),
                    disetujui_oleh: None,
                    waktu_persetujuan: None,
                    dikirim_oleh: None,
                    waktu_pengiriman: None,
                    diterima_oleh: None,
                    alasan_penolakan: None,
                    dibatalkan_oleh: None,
                    waktu_pembatalan: None,
                    status: StatusTransfer::Pending,
                }),
            }),
        )
            .into_response(),
        Err((status, message)) => {
            let safe_message = if status == StatusCode::INTERNAL_SERVER_ERROR {
                state.metrics.inc_db_error();
                tracing::error!("Gagal membuat transfer stok: {}", message);
                "Gagal membuat permintaan transfer stok.".to_string()
            } else {
                message
            };
            (
                status,
                Json(ApiResponse::<TransferStokModel> {
                    status: "error".to_string(),
                    message: safe_message,
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

pub async fn update_status_transfer(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateStatusTransferRequest>,
) -> impl IntoResponse {
    if !transfer_role_allowed(&claims.role) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Role tidak berwenang memproses transfer stok.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let next_status = match &payload.status {
        StatusTransfer::Disetujui => "disetujui",
        StatusTransfer::Ditolak => "ditolak",
        StatusTransfer::Dikirim => "dikirim",
        StatusTransfer::Diterima => "diterima",
        StatusTransfer::Dibatalkan => "dibatalkan",
        StatusTransfer::Pending => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Status pending tidak dapat ditetapkan melalui endpoint transisi."
                        .to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };
    if next_status == "ditolak" && payload.alasan.as_deref().unwrap_or("").trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Alasan penolakan wajib diisi.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let result: Result<(), (StatusCode, String)> = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        let row = sqlx::query_as::<_, (i32, i32, i32, i32, String, Option<i32>)>(
            "SELECT sm.inventory_id, sm.unit_asal_id, sm.unit_tujuan_id, sm.qty, sm.status, sm.diminta_oleh
             FROM stock_movements sm
             JOIN business_units ua ON ua.id = sm.unit_asal_id
             JOIN business_units ut ON ut.id = sm.unit_tujuan_id
             WHERE sm.id = $1 AND sm.tipe = 'transfer'
               AND ua.owner_id = $2 AND ut.owner_id = $2
             FOR UPDATE OF sm",
        )
        .bind(id as i32)
        .bind(claims.owner_id as i32)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        let Some((inventory_id, source_id, target_id, qty, current_status, requested_by)) = row
        else {
            return Err((StatusCode::NOT_FOUND, "Transfer tidak ditemukan.".to_string()));
        };
        // Otorisasi per pihak yang bertanggung jawab:
        // - disetujui / ditolak / dikirim: wewenang Unit Asal (pemilik stok) atau Owner
        // - diterima: wewenang Unit Tujuan (penerima barang) atau Owner
        // - dibatalkan: boleh oleh pemohon, Unit Asal, Unit Tujuan, atau Owner (sebelum dikirim)
        match next_status {
            "disetujui" | "ditolak" | "dikirim" => {
                if let Err(response) = ensure_unit_access_with_executor(
                    &mut *tx,
                    &state.metrics,
                    &claims,
                    source_id as i64,
                )
                .await
                {
                    return Err((
                        response.status(),
                        "Hanya Owner atau pengelola Unit Asal yang berwenang menyetujui, menolak, atau mengirim transfer."
                            .to_string(),
                    ));
                }
            }
            "diterima" => {
                if let Err(response) = ensure_unit_access_with_executor(
                    &mut *tx,
                    &state.metrics,
                    &claims,
                    target_id as i64,
                )
                .await
                {
                    return Err((
                        response.status(),
                        "Hanya Owner atau pengelola Unit Tujuan yang berwenang mengonfirmasi penerimaan barang."
                            .to_string(),
                    ));
                }
            }
            "dibatalkan" => {
                let is_requester = requested_by == Some(claims.user_id as i32);
                let has_source = ensure_unit_access_with_executor(
                    &mut *tx,
                    &state.metrics,
                    &claims,
                    source_id as i64,
                )
                .await
                .is_ok();
                let has_target = ensure_unit_access_with_executor(
                    &mut *tx,
                    &state.metrics,
                    &claims,
                    target_id as i64,
                )
                .await
                .is_ok();
                if !is_requester && !has_source && !has_target {
                    return Err((
                        StatusCode::FORBIDDEN,
                        "Anda tidak berwenang membatalkan permintaan transfer ini.".to_string(),
                    ));
                }
            }
            _ => unreachable!(),
        }
        if !valid_transfer_transition(&current_status, next_status) {
            return Err((
                StatusCode::CONFLICT,
                format!("Transisi transfer dari {current_status} ke {next_status} tidak valid."),
            ));
        }

        match next_status {
            "disetujui" => {
                let updated = sqlx::query(
                    "UPDATE inventories SET reserved_qty = reserved_qty + $1
                     WHERE id = $2 AND qty - reserved_qty >= $1",
                )
                .bind(qty)
                .bind(inventory_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
                if updated.rows_affected() != 1 {
                    return Err((StatusCode::CONFLICT, "Stok tersedia tidak mencukupi untuk reservasi.".to_string()));
                }
                sqlx::query("UPDATE stock_movements SET status = 'disetujui', disetujui_oleh = $1, waktu_persetujuan = now() WHERE id = $2")
                    .bind(claims.user_id as i32).bind(id as i32).execute(&mut *tx).await
                    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
            }
            "dikirim" => {
                let updated = sqlx::query(
                    "UPDATE inventories SET qty = qty - $1, reserved_qty = reserved_qty - $1
                     WHERE id = $2 AND qty >= $1 AND reserved_qty >= $1",
                )
                .bind(qty)
                .bind(inventory_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
                if updated.rows_affected() != 1 {
                    return Err((StatusCode::CONFLICT, "Stok sumber tidak konsisten dengan reservasi.".to_string()));
                }
                sqlx::query("UPDATE stock_movements SET status = 'dikirim', dikirim_oleh = $1, waktu_pengiriman = now() WHERE id = $2")
                    .bind(claims.user_id as i32).bind(id as i32).execute(&mut *tx).await
                    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
            }
            "diterima" => {
                sqlx::query(
                    "INSERT INTO inventories (unit_id, product_id, qty, min_stock)
                     SELECT $1, product_id, $2, min_stock FROM inventories WHERE id = $3
                     ON CONFLICT (unit_id, product_id) DO UPDATE SET qty = inventories.qty + EXCLUDED.qty",
                )
                .bind(target_id)
                .bind(qty)
                .bind(inventory_id)
                .execute(&mut *tx)
                .await
                .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
                sqlx::query("UPDATE stock_movements SET status = 'diterima', waktu_terima = now(), diterima_oleh = $1 WHERE id = $2")
                    .bind(claims.user_id as i32).bind(id as i32).execute(&mut *tx).await
                    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
            }
            "ditolak" | "dibatalkan" => {
                if current_status == "disetujui" {
                    let updated = sqlx::query(
                        "UPDATE inventories SET reserved_qty = reserved_qty - $1
                         WHERE id = $2 AND reserved_qty >= $1",
                    )
                    .bind(qty)
                    .bind(inventory_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
                    if updated.rows_affected() != 1 {
                        return Err((StatusCode::CONFLICT, "Reservasi stok tidak konsisten.".to_string()));
                    }
                }
                if next_status == "ditolak" {
                    sqlx::query("UPDATE stock_movements SET status = 'ditolak', ditolak_oleh = $1, waktu_penolakan = now(), alasan_penolakan = $2 WHERE id = $3")
                        .bind(claims.user_id as i32).bind(payload.alasan.as_deref()).bind(id as i32)
                        .execute(&mut *tx).await
                        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
                } else {
                    sqlx::query("UPDATE stock_movements SET status = 'dibatalkan', dibatalkan_oleh = $1, waktu_pembatalan = now() WHERE id = $2")
                        .bind(claims.user_id as i32).bind(id as i32).execute(&mut *tx).await
                        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
                }
            }
            _ => unreachable!(),
        }
        sqlx::query(
            "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail)
             VALUES ($1, $2, $3, $4, 'Gudang', $5, $6)",
        )
        .bind(claims.owner_id as i32)
        .bind(&claims.sub)
        .bind(&claims.role)
        .bind(format!("Transfer {next_status}"))
        .bind(format!("Transfer #{id}"))
        .bind(payload.alasan.as_deref().unwrap_or("Perubahan status transfer"))
        .execute(&mut *tx)
        .await
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        tx.commit()
            .await
            .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()))?;
        Ok(())
    }
    .await;

    match result {
        Ok(()) => (
            StatusCode::OK,
            Json(ApiResponse::<()> {
                status: "success".to_string(),
                message: format!("Transfer #{id} berhasil diproses menjadi {next_status}."),
                data: None,
            }),
        )
            .into_response(),
        Err((status, message)) => {
            let safe_message = if status == StatusCode::INTERNAL_SERVER_ERROR {
                state.metrics.inc_db_error();
                tracing::error!("Gagal memperbarui status transfer #{}: {}", id, message);
                "Gagal memperbarui status transfer stok.".to_string()
            } else {
                message
            };
            (
                status,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: safe_message,
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod transfer_tests {
    use super::{transfer_role_allowed, transfer_stock_available, valid_transfer_transition};

    #[test]
    fn transfer_approval_and_rejection_transitions_are_valid() {
        assert!(valid_transfer_transition("pending", "disetujui"));
        assert!(valid_transfer_transition("pending", "ditolak"));
        assert!(valid_transfer_transition("disetujui", "ditolak"));
    }

    #[test]
    fn sent_transfer_can_only_be_received_once() {
        assert!(valid_transfer_transition("dikirim", "diterima"));
        assert!(!valid_transfer_transition("diterima", "diterima"));
        assert!(!valid_transfer_transition("disetujui", "diterima"));
    }

    #[test]
    fn duplicate_processing_and_invalid_transitions_are_rejected() {
        assert!(!valid_transfer_transition("disetujui", "disetujui"));
        assert!(!valid_transfer_transition("pending", "dikirim"));
        assert!(!valid_transfer_transition("ditolak", "disetujui"));
    }

    #[test]
    fn insufficient_or_invalid_stock_is_rejected() {
        assert!(transfer_stock_available(10, 4, 6));
        assert!(!transfer_stock_available(10, 5, 6));
        assert!(!transfer_stock_available(4, 5, 1));
        assert!(!transfer_stock_available(10, 0, 0));
    }

    #[test]
    fn transfer_processing_is_restricted_to_approved_roles() {
        assert!(transfer_role_allowed("owner"));
        assert!(transfer_role_allowed("manager"));
        assert!(transfer_role_allowed("kepala_gudang"));
        assert!(!transfer_role_allowed("kasir"));
        assert!(!transfer_role_allowed("auditor"));
    }
}
