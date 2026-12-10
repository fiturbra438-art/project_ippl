use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use rust_decimal::prelude::ToPrimitive;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::ensure_unit_access;
use crate::models::{Claims, ProdukModel};
use crate::schemas::{
    AdjustStokRequest, ApiResponse, CreateProdukRequest, ImportProdukError, ImportProdukRequest,
    ImportProdukResponse, UpdateProdukRequest,
};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct ProdukQuery {
    pub unit_id: Option<i64>,
}

fn normalize_produk_tipe(raw: Option<&str>) -> String {
    match raw.map(|s| s.trim().to_lowercase()).as_deref() {
        Some("jasa") => "jasa".to_string(),
        Some("rental") => "rental".to_string(),
        _ => "barang".to_string(),
    }
}

fn normalize_produk_satuan(raw: Option<&str>, tipe: &str) -> String {
    if let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) {
        return val.chars().take(20).collect();
    }
    match tipe {
        "jasa" => "layanan".to_string(),
        "rental" => "jam".to_string(),
        _ => "pcs".to_string(),
    }
}

// 1. LIST PRODUK (Membaca langsung dari tabel PostgreSQL products & inventories)
pub async fn list_produk(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(query): Query<ProdukQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    if let Some(uid) = query.unit_id {
        if let Err(response) = ensure_unit_access(&state, &claims, uid).await {
            return response.into_response();
        }
    }

    type ProdukRow = (
        i32,
        i32,
        i32,
        String,
        String,
        rust_decimal::Decimal,
        rust_decimal::Decimal,
        i32,
        i32,
        Option<String>,
        Option<String>,
    );

    let rows = if let Some(uid) = query.unit_id {
        sqlx::query_as::<_, ProdukRow>(
            "SELECT p.id, p.owner_id, i.unit_id, p.nama, p.sku, p.harga_beli, p.harga_jual, i.qty, i.min_stock, p.kategori, p.satuan
             FROM products p
             JOIN inventories i ON p.id = i.product_id
             WHERE p.owner_id = $1 AND i.unit_id = $2
               AND ($3 = 'owner' OR EXISTS (SELECT 1 FROM user_units uu WHERE uu.user_id = $4 AND uu.unit_id = i.unit_id))
             ORDER BY p.id ASC"
        )
        .bind(owner_id as i32)
        .bind(uid as i32)
        .bind(&claims.role)
        .bind(claims.user_id as i32)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query_as::<_, ProdukRow>(
            "SELECT p.id, p.owner_id, COALESCE(i.unit_id, 1), p.nama, p.sku, p.harga_beli, p.harga_jual, COALESCE(i.qty, 0), COALESCE(i.min_stock, 5), p.kategori, p.satuan
             FROM products p
             LEFT JOIN inventories i ON p.id = i.product_id
              WHERE p.owner_id = $1
                AND ($2 = 'owner' OR EXISTS (SELECT 1 FROM user_units uu WHERE uu.user_id = $3 AND uu.unit_id = i.unit_id))
              ORDER BY i.unit_id ASC NULLS LAST, p.id ASC"
        )
        .bind(owner_id as i32)
        .bind(&claims.role)
        .bind(claims.user_id as i32)
        .fetch_all(&state.db)
        .await
    };

    let hasil: Vec<ProdukModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| {
                let tipe = normalize_produk_tipe(r.9.as_deref());
                let satuan = normalize_produk_satuan(r.10.as_deref(), &tipe);
                ProdukModel {
                    id: r.0 as i64,
                    owner_id: r.1 as i64,
                    unit_id: r.2 as i64,
                    nama: r.3,
                    sku: r.4,
                    harga_beli: r.5.to_f64().unwrap_or(0.0),
                    harga_jual: r.6.to_f64().unwrap_or(0.0),
                    stok: r.7,
                    min_stok: r.8,
                    tipe,
                    satuan,
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<ProdukModel>> {
            status: "success".to_string(),
            message: format!(
                "Berhasil mengambil {} produk dari database PostgreSQL.",
                hasil.len()
            ),
            data: Some(hasil),
        }),
    )
        .into_response()
}

// 2. PRODUK STOK KRITIS (Membaca langsung dari VIEW view_produk_stok_kritis)
pub async fn list_low_stock(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let unit_ids = match crate::auth::accessible_unit_ids(&state, &claims).await {
        Ok(ids) => ids,
        Err(response) => return response.into_response(),
    };

    let rows = sqlx::query_as::<_, (i32, i32, String, String, rust_decimal::Decimal, rust_decimal::Decimal, i32, i32, Option<String>, Option<String>)>(
        "SELECT v.product_id, v.unit_id, v.nama_produk, v.sku, v.harga_beli, v.harga_jual, v.stok_saat_ini, v.batas_minimum, p.kategori, p.satuan
         FROM view_produk_stok_kritis v
         JOIN business_units b ON v.unit_id = b.id
         JOIN products p ON p.id = v.product_id
          WHERE b.owner_id = $1 AND v.unit_id = ANY($2)
            AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'"
    )
    .bind(owner_id as i32)
    .bind(&unit_ids)
    .fetch_all(&state.db)
    .await;

    let kritis: Vec<ProdukModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| {
                let tipe = normalize_produk_tipe(r.8.as_deref());
                let satuan = normalize_produk_satuan(r.9.as_deref(), &tipe);
                ProdukModel {
                    id: r.0 as i64,
                    owner_id,
                    unit_id: r.1 as i64,
                    nama: r.2,
                    sku: r.3,
                    harga_beli: r.4.to_f64().unwrap_or(0.0),
                    harga_jual: r.5.to_f64().unwrap_or(0.0),
                    stok: r.6,
                    min_stok: r.7,
                    tipe,
                    satuan,
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<ProdukModel>> {
            status: "success".to_string(),
            message: format!(
                "Terdapat {} produk dengan stok kritis (View Database).",
                kritis.len()
            ),
            data: Some(kritis),
        }),
    )
        .into_response()
}

// 3. DETAIL PRODUK
pub async fn get_produk_detail(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    let row = sqlx::query_as::<_, (i32, i32, i32, String, String, rust_decimal::Decimal, rust_decimal::Decimal, i32, i32, Option<String>, Option<String>)>(
        "SELECT p.id, p.owner_id, i.unit_id, p.nama, p.sku, p.harga_beli, p.harga_jual, i.qty, i.min_stock, p.kategori, p.satuan
         FROM products p
         JOIN inventories i ON p.id = i.product_id
          WHERE p.id = $1 AND p.owner_id = $2
            AND ($3 = 'owner' OR EXISTS (SELECT 1 FROM user_units uu WHERE uu.user_id = $4 AND uu.unit_id = i.unit_id))
          ORDER BY i.unit_id ASC LIMIT 1"
    )
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .bind(&claims.role)
    .bind(claims.user_id as i32)
    .fetch_optional(&state.db)
    .await;

    match row {
        Ok(Some(r)) => {
            let tipe = normalize_produk_tipe(r.9.as_deref());
            let satuan = normalize_produk_satuan(r.10.as_deref(), &tipe);
            (
                StatusCode::OK,
                Json(ApiResponse::<ProdukModel> {
                    status: "success".to_string(),
                    message: "Detail produk ditemukan.".to_string(),
                    data: Some(ProdukModel {
                        id: r.0 as i64,
                        owner_id: r.1 as i64,
                        unit_id: r.2 as i64,
                        nama: r.3,
                        sku: r.4,
                        harga_beli: r.5.to_f64().unwrap_or(0.0),
                        harga_jual: r.6.to_f64().unwrap_or(0.0),
                        stok: r.7,
                        min_stok: r.8,
                        tipe,
                        satuan,
                    }),
                }),
            )
                .into_response()
        }
        _ => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Produk tidak ditemukan di database.".to_string(),
                data: None,
            }),
        )
            .into_response(),
    }
}

// 4. TAMBAH PRODUK (Tersimpan Permanen ke PostgreSQL products & inventories)
pub async fn create_produk(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreateProdukRequest>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let aktor_role = claims.role.as_str();
    if !["owner", "manager"].contains(&aktor_role) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Role tidak boleh mengelola produk.".to_string(),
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
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Unit usaha bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    // Validasi wewenang: Kasir dilarang mengatur harga dan membuat produk baru
    if aktor_role == "kasir" {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Akses ditolak: Penetapan harga modal dan harga jual hanya memiliki wewenang pada Manager atau Owner.".to_string(),
                data: None,
            }),
        ).into_response();
    }

    if payload.nama.trim().is_empty() || payload.sku.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Nama produk dan SKU wajib diisi.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if payload.harga_beli < 0.0 || payload.harga_jual < 0.0 || payload.stok < 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Harga beli, harga jual, dan stok awal tidak boleh bernilai negatif."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let harga_beli_dec = match crate::pos::parse_non_negative_decimal(payload.harga_beli, "Harga beli") {
        Ok(d) => d,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let harga_jual_dec = match crate::pos::parse_non_negative_decimal(payload.harga_jual, "Harga jual") {
        Ok(d) => d,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let tipe = normalize_produk_tipe(payload.tipe.as_deref());
    let satuan = normalize_produk_satuan(payload.satuan.as_deref(), &tipe);
    let stok_awal = if tipe == "jasa" { 0 } else { payload.stok };
    let min_stock = if tipe == "jasa" {
        0
    } else {
        payload.min_stok.unwrap_or(5)
    };
    if min_stock < 0 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Stok minimum tidak boleh negatif.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi create_produk: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memulai penyimpanan produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let prod_row: Result<(i32,), sqlx::Error> = sqlx::query_as(
        "INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan, created_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         RETURNING id"
    )
    .bind(owner_id as i32)
    .bind(&payload.sku)
    .bind(&payload.nama)
    .bind(&tipe)
    .bind(harga_beli_dec)
    .bind(harga_jual_dec)
    .bind(&satuan)
    .fetch_one(&mut *tx)
    .await;

    let prod_id = match prod_row {
        Ok(r) => r.0,
        Err(e) => {
            tracing::warn!("Gagal menyimpan produk baru owner #{}: {}", owner_id, e);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal menyimpan produk. Pastikan SKU belum digunakan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let inventory_result = sqlx::query(
        "INSERT INTO inventories (unit_id, product_id, qty, min_stock, created_at)
         VALUES ($1, $2, $3, $4, now())",
    )
    .bind(payload.unit_id as i32)
    .bind(prod_id)
    .bind(stok_awal)
    .bind(min_stock)
    .execute(&mut *tx)
    .await;
    if let Err(e) = inventory_result {
        tracing::error!("Gagal menyimpan inventaris produk #{}: {}", prod_id, e);
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Gagal menyimpan data inventaris produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit transaksi create_produk: {}", e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Gagal menyelesaikan penyimpanan produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let new_produk = ProdukModel {
        id: prod_id as i64,
        owner_id,
        unit_id: payload.unit_id,
        nama: payload.nama,
        sku: payload.sku,
        harga_beli: payload.harga_beli,
        harga_jual: payload.harga_jual,
        stok: stok_awal,
        min_stok: min_stock,
        tipe,
        satuan,
    };

    (
        StatusCode::CREATED,
        Json(ApiResponse::<ProdukModel> {
            status: "success".to_string(),
            message: "Produk berhasil ditambahkan dan tersimpan permanen di database PostgreSQL."
                .to_string(),
            data: Some(new_produk),
        }),
    )
        .into_response()
}

// 4b. IMPOR PRODUK BATCH (validasi semua baris, lalu all-or-nothing)
pub async fn import_produk(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<ImportProdukRequest>,
) -> impl IntoResponse {
    if !["owner", "manager"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ImportProdukResponse> {
                status: "error".to_string(),
                message: "Role tidak boleh mengimpor produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if let Err(response) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return response.into_response();
    }
    if payload.rows.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ImportProdukResponse> {
                status: "error".to_string(),
                message: "Tidak ada baris produk untuk diimpor.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if payload.rows.len() > 2000 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ImportProdukResponse> {
                status: "error".to_string(),
                message: "Maksimal 2000 baris per impor.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let mut errors: Vec<ImportProdukError> = Vec::new();
    let mut parsed_prices: Vec<(rust_decimal::Decimal, rust_decimal::Decimal)> =
        Vec::with_capacity(payload.rows.len());
    let mut seen_sku = std::collections::HashSet::new();
    for (idx, row) in payload.rows.iter().enumerate() {
        let baris = idx + 1;
        let sku = row.sku.trim();
        let nama = row.nama.trim();
        let mut pesan = Vec::new();
        if sku.is_empty() {
            pesan.push("SKU wajib diisi");
        }
        if nama.is_empty() {
            pesan.push("nama wajib diisi");
        }
        let beli_dec = crate::pos::parse_non_negative_decimal(row.harga_beli, "harga_beli");
        if beli_dec.is_err() {
            pesan.push("harga_beli tidak valid atau melebihi batas");
        }
        let jual_dec = crate::pos::parse_non_negative_decimal(row.harga_jual, "harga_jual");
        if jual_dec.is_err() {
            pesan.push("harga_jual tidak valid atau melebihi batas");
        }
        if row.stok < 0 {
            pesan.push("stok tidak boleh negatif");
        }
        if row.min_stok.unwrap_or(0) < 0 {
            pesan.push("min_stok tidak boleh negatif");
        }
        if !sku.is_empty() && !seen_sku.insert(sku.to_lowercase()) {
            pesan.push("SKU duplikat di dalam file");
        }
        if !pesan.is_empty() {
            errors.push(ImportProdukError {
                baris,
                pesan: pesan.join(", "),
            });
        } else {
            parsed_prices.push((beli_dec.unwrap(), jual_dec.unwrap()));
        }
    }

    if errors.is_empty() {
        let skus_lower: Vec<String> = payload
            .rows
            .iter()
            .map(|row| row.sku.trim().to_lowercase())
            .collect();
        let existing_lower: std::collections::HashSet<String> = sqlx::query_scalar(
            "SELECT LOWER(sku) FROM products WHERE owner_id = $1 AND LOWER(sku) = ANY($2)",
        )
        .bind(claims.owner_id as i32)
        .bind(&skus_lower)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default()
        .into_iter()
        .collect();
        if !existing_lower.is_empty() {
            for (idx, row) in payload.rows.iter().enumerate() {
                let sku_trimmed = row.sku.trim();
                if existing_lower.contains(&sku_trimmed.to_lowercase()) {
                    errors.push(ImportProdukError {
                        baris: idx + 1,
                        pesan: format!("SKU '{}' sudah terdaftar", sku_trimmed),
                    });
                }
            }
        }
    }

    if !errors.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ImportProdukResponse> {
                status: "error".to_string(),
                message: "Impor dibatalkan; tidak ada produk yang disimpan.".to_string(),
                data: Some(ImportProdukResponse {
                    berhasil: 0,
                    gagal: errors.len(),
                    produk_ids: Vec::new(),
                    errors,
                }),
            }),
        )
            .into_response();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi import_produk: {}", error);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<ImportProdukResponse> {
                    status: "error".to_string(),
                    message: "Gagal memulai transaksi impor produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let mut produk_ids = Vec::with_capacity(payload.rows.len());
    for (row, (harga_beli_dec, harga_jual_dec)) in payload.rows.iter().zip(parsed_prices.into_iter()) {
        let min_stok = row.min_stok.unwrap_or(5);
        let inserted: Result<(i32,), sqlx::Error> = sqlx::query_as(
            "INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan, created_at)
             VALUES ($1, $2, $3, 'Umum', $4, $5, 'pcs', now())
             RETURNING id",
        )
        .bind(claims.owner_id as i32)
        .bind(row.sku.trim())
        .bind(row.nama.trim())
        .bind(harga_beli_dec)
        .bind(harga_jual_dec)
        .fetch_one(&mut *tx)
        .await;
        let prod_id = match inserted {
            Ok((id,)) => id,
            Err(error) => {
                let _ = tx.rollback().await;
                tracing::warn!("Impor produk dibatalkan (insert products): {}", error);
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<ImportProdukResponse> {
                        status: "error".to_string(),
                        message: "Impor dibatalkan karena konflik data produk atau SKU.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        };
        if let Err(error) = sqlx::query(
            "INSERT INTO inventories (unit_id, product_id, qty, min_stock, created_at)
             VALUES ($1, $2, $3, $4, now())",
        )
        .bind(payload.unit_id as i32)
        .bind(prod_id)
        .bind(row.stok)
        .bind(min_stok)
        .execute(&mut *tx)
        .await
        {
            let _ = tx.rollback().await;
            tracing::error!("Impor produk dibatalkan (insert inventories): {}", error);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ImportProdukResponse> {
                    status: "error".to_string(),
                    message: "Impor dibatalkan saat menyimpan data stok awal.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        produk_ids.push(prod_id as i64);
    }

    if let Err(error) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit import_produk: {}", error);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<ImportProdukResponse> {
                status: "error".to_string(),
                message: "Gagal menyelesaikan impor produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let jumlah = produk_ids.len();
    (
        StatusCode::CREATED,
        Json(ApiResponse::<ImportProdukResponse> {
            status: "success".to_string(),
            message: format!("{jumlah} produk berhasil diimpor."),
            data: Some(ImportProdukResponse {
                berhasil: jumlah,
                gagal: 0,
                produk_ids,
                errors: Vec::new(),
            }),
        }),
    )
        .into_response()
}

// 5. UPDATE PRODUK (PostgreSQL update)
pub async fn update_produk(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateProdukRequest>,
) -> impl IntoResponse {
    if !["owner", "manager"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Role tidak boleh mengelola produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if payload
        .nama
        .as_ref()
        .is_some_and(|value| value.trim().is_empty())
        || payload
            .sku
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        || payload
            .harga_beli
            .is_some_and(|value| !value.is_finite() || value < 0.0)
        || payload
            .harga_jual
            .is_some_and(|value| !value.is_finite() || value < 0.0)
        || payload.stok.is_some_and(|value| value < 0)
        || payload.min_stok.is_some_and(|value| value < 0)
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Data produk tidak valid.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let product_valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM products p JOIN inventories i ON i.product_id = p.id WHERE p.id = $1 AND p.owner_id = $2 AND ($3 = 'owner' OR EXISTS (SELECT 1 FROM user_units uu WHERE uu.user_id = $4 AND uu.unit_id = i.unit_id)))",
    )
    .bind(id as i32).bind(claims.owner_id as i32).bind(&claims.role).bind(claims.user_id as i32)
    .fetch_one(&state.db).await.unwrap_or(false);
    if !product_valid {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Produk tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let edits_master_fields = payload.nama.is_some()
        || payload.sku.is_some()
        || payload.harga_beli.is_some()
        || payload.harga_jual.is_some();
    if claims.role != "owner" && edits_master_fields {
        let shared_outside_scope: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1
                FROM inventories i
                JOIN business_units bu ON bu.id = i.unit_id
                WHERE i.product_id = $1
                  AND bu.owner_id = $2
                  AND NOT EXISTS (
                      SELECT 1 FROM user_units uu
                      WHERE uu.user_id = $3 AND uu.unit_id = i.unit_id
                  )
            )",
        )
        .bind(id as i32)
        .bind(claims.owner_id as i32)
        .bind(claims.user_id as i32)
        .fetch_one(&state.db)
        .await
        .unwrap_or(true);
        if shared_outside_scope {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Produk dipakai di cabang lain di luar wewenang Anda. Hanya Owner yang dapat mengubah data master produk lintas cabang.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    // Stok/min_stok bersifat per-unit: tentukan unit target secara eksplisit.
    let mut target_unit_id: Option<i32> = None;
    if payload.stok.is_some() || payload.min_stok.is_some() {
        if let Some(uid) = payload.unit_id {
            if let Err(response) = ensure_unit_access(&state, &claims, uid).await {
                return response;
            }
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM inventories WHERE product_id = $1 AND unit_id = $2)",
            )
            .bind(id as i32)
            .bind(uid as i32)
            .fetch_one(&state.db)
            .await
            .unwrap_or(false);
            if !exists {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: "Stok produk tidak ditemukan pada unit tersebut.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            target_unit_id = Some(uid as i32);
        } else {
            let units: Vec<i32> = sqlx::query_scalar(
                "SELECT i.unit_id FROM inventories i JOIN business_units b ON b.id = i.unit_id WHERE i.product_id = $1 AND b.owner_id = $2 ORDER BY i.unit_id",
            )
            .bind(id as i32)
            .bind(claims.owner_id as i32)
            .fetch_all(&state.db)
            .await
            .unwrap_or_default();
            if units.len() > 1 {
                return (
                    StatusCode::CONFLICT,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: "Produk ini tercatat di lebih dari satu unit. Sertakan unit_id untuk menentukan unit yang diubah.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            let Some(unit_id) = units.first().copied() else {
                return (
                    StatusCode::NOT_FOUND,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: "Stok produk belum tercatat di unit manapun.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            };
            target_unit_id = Some(unit_id);
        }
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(error) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi update_produk #{}: {}", id, error);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memulai pembaruan produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };
    if let Some(value) = &payload.nama {
        let result = sqlx::query("UPDATE products SET nama = $1 WHERE id = $2 AND owner_id = $3")
            .bind(value.trim())
            .bind(id as i32)
            .bind(claims.owner_id as i32)
            .execute(&mut *tx)
            .await;
        if let Err(error) = result {
            tracing::error!("Gagal memperbarui nama produk #{}: {}", id, error);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui nama produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(value) = &payload.sku {
        let result = sqlx::query("UPDATE products SET sku = $1 WHERE id = $2 AND owner_id = $3")
            .bind(value.trim())
            .bind(id as i32)
            .bind(claims.owner_id as i32)
            .execute(&mut *tx)
            .await;
        if let Err(error) = result {
            tracing::warn!("Gagal memperbarui SKU produk #{}: {}", id, error);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui SKU produk (kemungkinan SKU sudah digunakan).".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(value) = payload.harga_beli {
        let dec = match crate::pos::parse_non_negative_decimal(value, "Harga beli") {
            Ok(d) => d,
            Err((status, msg)) => {
                return (
                    status,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: msg,
                        data: None,
                    }),
                )
                    .into_response();
            }
        };
        let result =
            sqlx::query("UPDATE products SET harga_beli = $1 WHERE id = $2 AND owner_id = $3")
                .bind(dec)
                .bind(id as i32)
                .bind(claims.owner_id as i32)
                .execute(&mut *tx)
                .await;
        if let Err(error) = result {
            tracing::error!("Gagal memperbarui harga beli produk #{}: {}", id, error);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui harga beli produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(value) = payload.harga_jual {
        let dec = match crate::pos::parse_non_negative_decimal(value, "Harga jual") {
            Ok(d) => d,
            Err((status, msg)) => {
                return (
                    status,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: msg,
                        data: None,
                    }),
                )
                    .into_response();
            }
        };
        let result =
            sqlx::query("UPDATE products SET harga_jual = $1 WHERE id = $2 AND owner_id = $3")
                .bind(dec)
                .bind(id as i32)
                .bind(claims.owner_id as i32)
                .execute(&mut *tx)
                .await;
        if let Err(error) = result {
            tracing::error!("Gagal memperbarui harga jual produk #{}: {}", id, error);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui harga jual produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(value) = payload.stok {
        let unit_id = target_unit_id.expect("unit target sudah divalidasi");
        let result = sqlx::query("UPDATE inventories SET qty = $1 WHERE product_id = $2 AND unit_id = $3 AND $1 >= reserved_qty").bind(value).bind(id as i32).bind(unit_id).execute(&mut *tx).await;
        match result {
            Ok(done) if done.rows_affected() == 1 => {}
            Ok(_) => {
                return (
                    StatusCode::CONFLICT,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: "Stok baru lebih kecil dari jumlah yang sedang direservasi."
                            .to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
            Err(error) => {
                tracing::error!("Gagal memperbarui stok produk #{}: {}", id, error);
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<ProdukModel> {
                        status: "error".to_string(),
                        message: "Gagal memperbarui stok produk.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
    }
    if let Some(value) = payload.min_stok {
        let unit_id = target_unit_id.expect("unit target sudah divalidasi");
        let result = sqlx::query(
            "UPDATE inventories SET min_stock = $1 WHERE product_id = $2 AND unit_id = $3",
        )
        .bind(value)
        .bind(id as i32)
        .bind(unit_id)
        .execute(&mut *tx)
        .await;
        if let Err(error) = result {
            tracing::error!("Gagal memperbarui batas stok produk #{}: {}", id, error);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<ProdukModel> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui batas minimum stok.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Err(error) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit update produk #{}: {}", id, error);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<ProdukModel> {
                status: "error".to_string(),
                message: "Gagal menyimpan pembaruan produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    (
        StatusCode::OK,
        Json(ApiResponse::<()> {
            status: "success".to_string(),
            message: "Data produk di PostgreSQL berhasil diperbarui.".to_string(),
            data: None,
        }),
    )
        .into_response()
}

// 6. PENYESUAIAN STOK CEPAT
pub async fn adjust_stok(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
    Json(payload): Json<AdjustStokRequest>,
) -> impl IntoResponse {
    if !["owner", "manager", "kepala_gudang"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Role tidak boleh mengubah stok.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if let Err(response) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return response.into_response();
    }
    let res = sqlx::query(
        "UPDATE inventories i SET qty = i.qty + $1
         FROM products p
         WHERE i.product_id = p.id AND p.id = $2 AND p.owner_id = $3
           AND i.unit_id = $4 AND i.qty + $1 >= i.reserved_qty
           AND EXISTS (SELECT 1 FROM business_units u WHERE u.id = i.unit_id AND u.owner_id = $3)",
    )
    .bind(payload.penambahan)
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .bind(payload.unit_id as i32)
    .execute(&state.db)
    .await;

    match res {
        Ok(result) if result.rows_affected() == 1 => (
            StatusCode::OK,
            Json(ApiResponse::<()> {
                status: "success".to_string(),
                message: format!(
                    "Stok produk #{} berhasil disesuaikan ({}) di database.",
                    id, payload.penambahan
                ),
                data: None,
            }),
        )
            .into_response(),
        Ok(_) => (
            StatusCode::CONFLICT,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Stok tidak ditemukan atau pengurangan akan melanggar reservasi."
                    .to_string(),
                data: None,
            }),
        )
            .into_response(),
        Err(e) => {
            tracing::error!("Gagal adjust stok produk #{}: {}", id, e);
            (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal menyesuaikan stok produk.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// 7. HAPUS PRODUK (Transaksional, cek akses unit Manager & reserved_qty aktif)
pub async fn delete_produk(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    if !["owner", "manager"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Role tidak boleh menghapus produk.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi hapus produk #{}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memproses penghapusan produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // Kunci seluruh baris inventori produk ini terlebih dahulu untuk mencegah race condition transfer/checkout
    let inv_rows: Vec<(i32, i32)> = match sqlx::query_as(
        "SELECT i.unit_id, i.reserved_qty
         FROM inventories i
         JOIN business_units bu ON bu.id = i.unit_id
         WHERE i.product_id = $1 AND bu.owner_id = $2
         ORDER BY i.id ASC
         FOR UPDATE OF i",
    )
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .fetch_all(&mut *tx)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengunci inventori produk #{}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memeriksa inventori produk.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    if claims.role == "manager" {
        for (unit_id, _) in &inv_rows {
            if let Err(err) = crate::auth::ensure_unit_access_with_executor(
                &mut *tx,
                &state.metrics,
                &claims,
                *unit_id as i64,
            )
            .await
            {
                return err;
            }
        }
    }

    if inv_rows.iter().any(|(_, reserved)| *reserved > 0) {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Produk tidak dapat dihapus karena masih memiliki stok yang direservasi transfer aktif."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if let Err(e) = sqlx::query(
        "DELETE FROM inventories
         WHERE product_id = $1
           AND unit_id IN (SELECT id FROM business_units WHERE owner_id = $2)",
    )
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .execute(&mut *tx)
    .await
    {
        state.metrics.inc_db_error();
        tracing::error!("Gagal menghapus inventori produk #{}: {}", id, e);
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Produk tidak dapat dihapus karena masih terhubung dengan data stok."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let res = sqlx::query("DELETE FROM products WHERE id = $1 AND owner_id = $2")
        .bind(id as i32)
        .bind(claims.owner_id as i32)
        .execute(&mut *tx)
        .await;

    match res {
        Ok(r) if r.rows_affected() == 0 => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Produk tidak ditemukan atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response(),
        Ok(_) => match tx.commit().await {
            Ok(_) => (
                StatusCode::OK,
                Json(ApiResponse::<()> {
                    status: "success".to_string(),
                    message: format!("Produk #{} berhasil dihapus dari database PostgreSQL.", id),
                    data: None,
                }),
            )
                .into_response(),
            Err(e) => {
                state.metrics.inc_db_error();
                tracing::error!("Gagal commit hapus produk #{}: {}", id, e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<()> {
                        status: "error".to_string(),
                        message: "Gagal menyelesaikan penghapusan produk.".to_string(),
                        data: None,
                    }),
                )
                    .into_response()
            }
        },
        Err(e) => {
            tracing::warn!("Gagal menghapus produk #{}: {}", id, e);
            (
                StatusCode::CONFLICT,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Produk tidak dapat dihapus karena masih direferensikan oleh transaksi."
                        .to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}
