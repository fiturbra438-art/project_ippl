use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::Local;
use serde::Deserialize;
use std::sync::Arc;

use crate::auth::{accessible_unit_ids, ensure_roles, ensure_unit_access};
use crate::models::{
    Claims, JenisTransaksi, RefundItemModel, RefundModel, RentalServiceOrderModel, ShiftKasirModel,
    StatusShift, TransaksiDetailModel, TransaksiItemDetailModel, TransaksiModel,
};
use crate::schemas::{
    ApiResponse, BukaShiftRequest, CheckoutRequest, CreateTransaksiManualRequest,
    PaginatedResponse, RefundTransaksiRequest, ReturnRentalRequest, TutupShiftRequest,
    UpdateServiceStatusRequest,
};
use crate::state::AppState;

const MAX_MONETARY_AMOUNT: f64 = 999_999_999_999.99;

/// Memvalidasi angka moneter `f64` menjadi `Decimal` aman dalam batas `NUMERIC(14,2)`
/// tanpa silent zeroing (misalnya float finite `1e30`) atau overflow SQL.
pub(crate) fn parse_non_negative_decimal(
    value: f64,
    field_name: &str,
) -> Result<rust_decimal::Decimal, (StatusCode, String)> {
    if !value.is_finite() {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{field_name} harus berupa angka yang valid."),
        ));
    }
    if value < 0.0 {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{field_name} tidak boleh negatif."),
        ));
    }
    if value > MAX_MONETARY_AMOUNT {
        return Err((
            StatusCode::BAD_REQUEST,
            format!("{field_name} melebihi batas maksimum yang diizinkan (999.999.999.999,99)."),
        ));
    }
    rust_decimal::Decimal::from_f64_retain(value)
        .map(|d| d.round_dp(2))
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                format!("{field_name} tidak dapat dikonversi ke nilai desimal."),
            )
        })
}

#[derive(Debug, Deserialize)]
pub struct TransaksiQuery {
    pub unit_id: Option<i64>,
    pub jenis: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

pub(crate) fn bulatkan_dua(nilai: f64) -> f64 {
    (nilai * 100.0).round() / 100.0
}

pub(crate) fn hitung_nilai_refund(
    subtotal: rust_decimal::Decimal,
    qty_awal: i32,
    qty_refund: i32,
    faktor_diskon: rust_decimal::Decimal,
) -> rust_decimal::Decimal {
    if qty_awal <= 0 || qty_refund <= 0 || subtotal <= rust_decimal::Decimal::ZERO {
        return rust_decimal::Decimal::ZERO;
    }
    let dasar =
        subtotal * rust_decimal::Decimal::from(qty_refund) / rust_decimal::Decimal::from(qty_awal);
    let nilai = (dasar * faktor_diskon)
        .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    nilai.max(rust_decimal::Decimal::ZERO)
}

pub(crate) fn distribusi_void(
    mut nilai_items: Vec<rust_decimal::Decimal>,
    total_target: rust_decimal::Decimal,
) -> Vec<rust_decimal::Decimal> {
    if nilai_items.is_empty() {
        return nilai_items;
    }
    let sum: rust_decimal::Decimal = nilai_items.iter().sum();
    let delta = total_target - sum;
    if delta == rust_decimal::Decimal::ZERO {
        return nilai_items;
    }
    let idx = nilai_items
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0);
    nilai_items[idx] = (nilai_items[idx] + delta)
        .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
    nilai_items
}

pub(crate) fn refund_masih_boleh(
    total: rust_decimal::Decimal,
    sudah: rust_decimal::Decimal,
    baru: rust_decimal::Decimal,
) -> bool {
    baru > rust_decimal::Decimal::ZERO && sudah + baru <= total
}

// 1. STATUS SHIFT KASIR AKTIF (Membaca langsung dari tabel PostgreSQL cashier_shifts)
pub async fn get_shift_status(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
) -> impl IntoResponse {
    use rust_decimal::prelude::ToPrimitive;

    if let Err(err) = ensure_unit_access(&state, &claims, unit_id).await {
        return err;
    }

    // Pastikan unit usaha yang diminta memang milik tenant pengguna.
    let unit_valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM business_units WHERE id = $1 AND owner_id = $2)",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if !unit_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<Option<ShiftKasirModel>> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let shift_row = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            i32,
            String,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            i32,
            chrono::NaiveDateTime,
            Option<chrono::NaiveDateTime>,
            String,
        ),
    >(
        "SELECT id, unit_id, kasir_id, nama_kasir, modal_awal, total_penjualan_tunai, total_penjualan_non_tunai, total_transaksi, waktu_buka, waktu_tutup, status
         FROM cashier_shifts
         WHERE unit_id = $1 AND status = 'open'
         ORDER BY id DESC LIMIT 1",
    )
    .bind(unit_id as i32)
    .fetch_optional(&state.db)
    .await;

    let active_shift = match shift_row {
        Ok(Some(r)) => Some(ShiftKasirModel {
            id: r.0 as i64,
            unit_id: r.1 as i64,
            kasir_id: r.2 as i64,
            nama_kasir: r.3,
            modal_awal: r.4.to_f64().unwrap_or(0.0),
            total_penjualan_tunai: r.5.to_f64().unwrap_or(0.0),
            total_penjualan_non_tunai: r.6.to_f64().unwrap_or(0.0),
            total_transaksi: r.7,
            waktu_buka: r.8.format("%Y-%m-%d %H:%M").to_string(),
            waktu_tutup: r.9.map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            status: StatusShift::Open,
            selisih: None,
        }),
        _ => None,
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<Option<ShiftKasirModel>> {
            status: "success".to_string(),
            message: if active_shift.is_some() {
                "Shift kasir aktif ditemukan.".to_string()
            } else {
                "Tidak ada shift kasir yang sedang buka.".to_string()
            },
            data: Some(active_shift),
        }),
    )
        .into_response()
}

// 2. BUKA SHIFT KASIR (Memanggil Stored Procedure: CALL sp_buka_shift_kasir)
pub async fn buka_shift(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<BukaShiftRequest>,
) -> impl IntoResponse {
    if !["owner", "manager", "kasir"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ShiftKasirModel> {
                status: "error".to_string(),
                message: "Role Anda tidak berwenang membuka shift kasir.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if let Err(err) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return err;
    }

    // Pastikan unit usaha target milik tenant pengguna (mencegah buka shift lintas tenant).
    let unit_valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM business_units WHERE id = $1 AND owner_id = $2)",
    )
    .bind(payload.unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(false);

    if !unit_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ShiftKasirModel> {
                status: "error".to_string(),
                message: "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let modal_awal_dec = match parse_non_negative_decimal(payload.modal_awal, "Modal awal") {
        Ok(d) => d,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<ShiftKasirModel> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let kasir_id = claims.user_id;
    let kasir_nama = claims.sub.clone();

    let result: Result<(Option<i32>, Option<String>, Option<String>), sqlx::Error> =
        sqlx::query_as("CALL sp_buka_shift_kasir($1, $2, $3, $4, NULL, NULL, NULL)")
            .bind(payload.unit_id as i32)
            .bind(kasir_id as i32)
            .bind(&kasir_nama)
            .bind(modal_awal_dec)
            .fetch_one(&state.db)
            .await;

    match result {
        Ok((shift_id_opt, status_opt, pesan_opt)) => {
            let status_str = status_opt.unwrap_or_else(|| "error".to_string());
            let pesan_str = pesan_opt.unwrap_or_else(|| "Gagal membuka shift.".to_string());

            if status_str == "error" {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<ShiftKasirModel> {
                        status: "error".to_string(),
                        message: pesan_str,
                        data: None,
                    }),
                )
                    .into_response();
            }

            let shift_id = shift_id_opt.unwrap_or(0) as i64;
            let waktu_now = Local::now().format("%Y-%m-%d %H:%M").to_string();

            let new_shift = ShiftKasirModel {
                id: shift_id,
                unit_id: payload.unit_id,
                kasir_id,
                nama_kasir: kasir_nama,
                modal_awal: payload.modal_awal,
                total_penjualan_tunai: 0.0,
                total_penjualan_non_tunai: 0.0,
                total_transaksi: 0,
                waktu_buka: waktu_now,
                waktu_tutup: None,
                status: StatusShift::Open,
                selisih: None,
            };

            (
                StatusCode::CREATED,
                Json(ApiResponse::<ShiftKasirModel> {
                    status: "success".to_string(),
                    message: pesan_str,
                    data: Some(new_shift),
                }),
            )
                .into_response()
        }
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memanggil sp_buka_shift_kasir unit #{}: {}", payload.unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<ShiftKasirModel> {
                    status: "error".to_string(),
                    message: "Gagal membuka shift kasir. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// 3. TUTUP SHIFT KASIR (Memanggil Stored Procedure: CALL sp_tutup_shift_kasir)
pub async fn tutup_shift(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<TutupShiftRequest>,
) -> impl IntoResponse {
    if let Err(response) = crate::auth::ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return response.into_response();
    }
    let shift_unit: Option<i64> = sqlx::query_scalar(
        "SELECT s.unit_id::bigint FROM cashier_shifts s JOIN business_units u ON u.id = s.unit_id WHERE s.id = $1 AND u.owner_id = $2"
    )
    .bind(payload.shift_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);
    let shift_valid = shift_unit.is_some();
    if let Some(unit_id) = shift_unit {
        if let Err(err) = ensure_unit_access(&state, &claims, unit_id).await {
            return err;
        }
    }
    if !shift_valid {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ShiftKasirModel> {
                status: "error".to_string(),
                message: "Shift tidak ditemukan atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let uang_fisik_dec = match parse_non_negative_decimal(
        payload.uang_fisik_laci.unwrap_or(0.0),
        "Uang fisik laci",
    ) {
        Ok(d) => d,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<ShiftKasirModel> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let result: Result<
        (
            Option<rust_decimal::Decimal>,
            Option<String>,
            Option<String>,
        ),
        sqlx::Error,
    > = sqlx::query_as("CALL sp_tutup_shift_kasir($1, $2, NULL, NULL, NULL)")
        .bind(payload.shift_id as i32)
        .bind(uang_fisik_dec)
        .fetch_one(&state.db)
        .await;

    match result {
        Ok((selisih_opt, status_opt, pesan_opt)) => {
            use rust_decimal::prelude::ToPrimitive;
            let status_str = status_opt.unwrap_or_else(|| "error".to_string());
            let pesan_str = pesan_opt.unwrap_or_else(|| "Gagal menutup shift.".to_string());

            if status_str == "error" {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<ShiftKasirModel> {
                        status: "error".to_string(),
                        message: pesan_str,
                        data: None,
                    }),
                )
                    .into_response();
            }

            let closed_row = sqlx::query_as::<
                _,
                (
                    i32,
                    i32,
                    i32,
                    String,
                    rust_decimal::Decimal,
                    rust_decimal::Decimal,
                    rust_decimal::Decimal,
                    i32,
                    chrono::NaiveDateTime,
                    Option<chrono::NaiveDateTime>,
                ),
            >(
                "SELECT id, unit_id, kasir_id, nama_kasir, modal_awal, total_penjualan_tunai,
                        total_penjualan_non_tunai, total_transaksi, waktu_buka, waktu_tutup
                 FROM cashier_shifts
                 WHERE id = $1",
            )
            .bind(payload.shift_id as i32)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();

            let selisih_f64 = selisih_opt.and_then(|d| d.to_f64());
            let waktu_now = Local::now().format("%Y-%m-%d %H:%M").to_string();
            let shift_hasil = match closed_row {
                Some(r) => ShiftKasirModel {
                    id: r.0 as i64,
                    unit_id: r.1 as i64,
                    kasir_id: r.2 as i64,
                    nama_kasir: r.3,
                    modal_awal: r.4.to_f64().unwrap_or(0.0),
                    total_penjualan_tunai: r.5.to_f64().unwrap_or(0.0),
                    total_penjualan_non_tunai: r.6.to_f64().unwrap_or(0.0),
                    total_transaksi: r.7,
                    waktu_buka: r.8.format("%Y-%m-%d %H:%M").to_string(),
                    waktu_tutup: r
                        .9
                        .map(|t| t.format("%Y-%m-%d %H:%M").to_string())
                        .or(Some(waktu_now)),
                    status: StatusShift::Closed,
                    selisih: selisih_f64,
                },
                None => ShiftKasirModel {
                    id: payload.shift_id,
                    unit_id: shift_unit.unwrap_or(0),
                    kasir_id: claims.user_id,
                    nama_kasir: claims.sub.clone(),
                    modal_awal: 0.0,
                    total_penjualan_tunai: 0.0,
                    total_penjualan_non_tunai: 0.0,
                    total_transaksi: 0,
                    waktu_buka: waktu_now.clone(),
                    waktu_tutup: Some(waktu_now),
                    status: StatusShift::Closed,
                    selisih: selisih_f64,
                },
            };

            (
                StatusCode::OK,
                Json(ApiResponse::<ShiftKasirModel> {
                    status: "success".to_string(),
                    message: pesan_str,
                    data: Some(shift_hasil),
                }),
            )
                .into_response()
        }
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memanggil sp_tutup_shift_kasir shift #{}: {}", payload.shift_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<ShiftKasirModel> {
                    status: "error".to_string(),
                    message: "Gagal menutup shift kasir. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

pub(crate) async fn ensure_pos_ready_for_checkout(
    state: &AppState,
    claims: &Claims,
    unit_id: i64,
) -> Result<(), (StatusCode, String)> {
    let unit_row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT status, COALESCE(has_pos, true)
         FROM business_units
         WHERE id = $1 AND owner_id = $2",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| {
        state.metrics.inc_db_error();
        tracing::error!("Gagal memvalidasi status POS unit #{}: {}", unit_id, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Gagal memeriksa status unit usaha.".to_string(),
        )
    })?;

    let Some((is_active, has_pos)) = unit_row else {
        return Err((
            StatusCode::FORBIDDEN,
            "Unit usaha tidak valid atau bukan milik bisnis Anda.".to_string(),
        ));
    };

    if !is_active {
        return Err((
            StatusCode::BAD_REQUEST,
            "Unit usaha sedang non-aktif dan tidak dapat memproses transaksi.".to_string(),
        ));
    }

    if !has_pos {
        return Err((
            StatusCode::BAD_REQUEST,
            "Fitur Kasir POS sedang dinonaktifkan pada unit usaha ini.".to_string(),
        ));
    }

    if claims.role == "kasir" {
        let shift_open: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM cashier_shifts WHERE unit_id = $1 AND status = 'open')",
        )
        .bind(unit_id as i32)
        .fetch_one(&state.db)
        .await
        .map_err(|e| {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memeriksa status shift unit #{}: {}", unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Gagal memeriksa status shift kasir.".to_string(),
            )
        })?;

        if !shift_open {
            return Err((
                StatusCode::BAD_REQUEST,
                "Shift kasir belum dibuka pada unit ini. Buka shift terlebih dahulu sebelum bertransaksi.".to_string(),
            ));
        }
    }

    Ok(())
}

pub(crate) fn check_cashier_discount_limit(
    role: &str,
    max_percent: f64,
    gross_subtotal: rust_decimal::Decimal,
    total_discount: rust_decimal::Decimal,
) -> Result<(), (StatusCode, String)> {
    if role != "kasir" || total_discount <= rust_decimal::Decimal::ZERO || gross_subtotal <= rust_decimal::Decimal::ZERO {
        return Ok(());
    }
    let pct_dec = rust_decimal::Decimal::from_f64_retain(max_percent.clamp(0.0, 100.0))
        .unwrap_or_else(|| rust_decimal::Decimal::from(20));
    let max_allowed = (gross_subtotal * pct_dec / rust_decimal::Decimal::from(100)).round_dp(2);
    if total_discount > max_allowed {
        return Err((
            StatusCode::FORBIDDEN,
            format!(
                "Diskon melebihi batas wewenang Kasir (maksimal {:.0}% dari subtotal). Minta persetujuan Manager atau Owner.",
                max_percent
            ),
        ));
    }
    Ok(())
}

pub(crate) struct PreparedCheckout {
    pub items_json: serde_json::Value,
    pub diskon_dec: rust_decimal::Decimal,
    pub total_cek: rust_decimal::Decimal,
    pub stock_requirements: std::collections::BTreeMap<i64, i32>,
    pub has_adhoc_items: bool,
}

/// Memvalidasi daftar item keranjang, harga resmi dari master produk, diskon,
/// dan menghitung total belanja via `fn_hitung_total_belanja`.
/// Jika `verify_stock` = true, juga memeriksa kecukupan stok tanpa memotongnya.
pub(crate) async fn prepare_checkout_items(
    state: &AppState,
    owner_id: i64,
    unit_id: i64,
    actor_role: &str,
    items: &[crate::schemas::CheckoutItemRequest],
    diskon_nominal: Option<f64>,
    verify_stock: bool,
) -> Result<PreparedCheckout, (StatusCode, String)> {
    if items.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Keranjang belanja tidak boleh kosong.".to_string(),
        ));
    }

    let mut mapped_items: Vec<serde_json::Value> = Vec::new();
    let mut stock_requirements: std::collections::BTreeMap<i64, i32> =
        std::collections::BTreeMap::new();
    let mut gross_subtotal = rust_decimal::Decimal::ZERO;
    let mut total_item_discount = rust_decimal::Decimal::ZERO;
    let mut has_adhoc_items = false;

    for it in items {
        if it.jumlah <= 0 {
            return Err((
                StatusCode::BAD_REQUEST,
                "Jumlah produk harus lebih besar dari nol.".to_string(),
            ));
        }

        let client_tipe = it
            .tipe
            .clone()
            .unwrap_or_else(|| "barang".to_string())
            .to_lowercase();
        if !["barang", "rental", "jasa"].contains(&client_tipe.as_str()) {
            return Err((
                StatusCode::BAD_REQUEST,
                format!(
                    "Tipe item '{}' tidak valid. Pilihan: barang, rental, jasa.",
                    client_tipe
                ),
            ));
        }

        let durasi = it.durasi.unwrap_or(1);
        if !(1..=3650).contains(&durasi) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Durasi sewa/layanan harus antara 1 sampai 3650.".to_string(),
            ));
        }

        let prod_id_opt = it.produk_id.filter(|&id| id > 0);

        let (harga_final, nama_final, tipe_item) = if let Some(pid) = prod_id_opt {
            let info_server: Option<(rust_decimal::Decimal, String, Option<String>, i32)> =
                sqlx::query_as(
                    "SELECT p.harga_jual, p.nama, p.kategori, (i.qty - i.reserved_qty) AS stok_bebas
                     FROM products p
                     JOIN inventories i ON i.product_id = p.id
                     WHERE p.id = $1 AND p.owner_id = $2 AND i.unit_id = $3",
                )
                .bind(pid as i32)
                .bind(owner_id as i32)
                .bind(unit_id as i32)
                .fetch_optional(&state.db)
                .await
                .unwrap_or(None);

            match info_server {
                Some((harga_db, nama_db, kategori_db, stok_bebas)) => {
                    // Tipe item katalog selalu diturunkan dari master DB `products.kategori`
                    // untuk mencegah manipulasi `tipe: "jasa"` guna melewati pemotongan stok.
                    let db_tipe = match kategori_db
                        .as_deref()
                        .unwrap_or("barang")
                        .trim()
                        .to_lowercase()
                        .as_str()
                    {
                        "jasa" => "jasa".to_string(),
                        "rental" => "rental".to_string(),
                        _ => "barang".to_string(),
                    };

                    if matches!(db_tipe.as_str(), "barang" | "rental") {
                        let req_qty = stock_requirements.entry(pid).or_insert(0);
                        *req_qty = req_qty.checked_add(it.jumlah).ok_or_else(|| {
                            (
                                StatusCode::BAD_REQUEST,
                                "Jumlah total item melebihi batas maksimum.".to_string(),
                            )
                        })?;
                        if verify_stock && stok_bebas < *req_qty {
                            return Err((
                                StatusCode::BAD_REQUEST,
                                format!(
                                    "Gagal: Stok bebas untuk produk '{}' (#{}) tidak mencukupi (tersedia: {}, diminta: {}).",
                                    nama_db, pid, stok_bebas, *req_qty
                                ),
                            ));
                        }
                    }

                    // Untuk produk katalog (produk_id valid), harga selalu mengikuti master DB untuk mencegah price tampering.
                    // Untuk item rental & jasa katalog, kalikan dengan durasi agar konsisten dengan tampilan POS & struk
                    // (jumlah unit/qty terpisah dari durasi sewa/penggunaan jasa).
                    let harga_efektif = if matches!(db_tipe.as_str(), "rental" | "jasa") {
                        harga_db * rust_decimal::Decimal::from(durasi)
                    } else {
                        harga_db
                    };
                    let nama_item = it.nama.clone().unwrap_or(nama_db);
                    (harga_efektif, nama_item, db_tipe)
                }
                None => {
                    return Err((
                        StatusCode::FORBIDDEN,
                        format!(
                            "Produk ID #{} tidak ditemukan pada unit usaha ini atau bukan milik bisnis Anda.",
                            pid
                        ),
                    ));
                }
            }
        } else {
            has_adhoc_items = true;
            let h = match it.harga_satuan {
                Some(h) => parse_non_negative_decimal(h, "Harga satuan")?,
                None => rust_decimal::Decimal::ZERO,
            };
            let n = it
                .nama
                .clone()
                .unwrap_or_else(|| format!("Layanan {}", client_tipe.to_uppercase()));
            (h, n, client_tipe)
        };

        let diskon_item = match it.diskon {
            Some(d) => parse_non_negative_decimal(d, "Diskon item")?,
            None => rust_decimal::Decimal::ZERO,
        };

        let line_gross = harga_final * rust_decimal::Decimal::from(it.jumlah);
        gross_subtotal += line_gross;
        total_item_discount += diskon_item.min(line_gross);

        mapped_items.push(serde_json::json!({
            "product_id": prod_id_opt.unwrap_or(0),
            "nama": nama_final,
            "tipe": tipe_item,
            "qty": it.jumlah,
            "harga_satuan": harga_final,
            "diskon": diskon_item,
            "durasi": durasi,
            "unit_durasi": it.unit_durasi.clone().unwrap_or_else(|| "jam".to_string()),
            "catatan": it.catatan.clone().unwrap_or_default()
        }));
    }

    let items_json = serde_json::Value::Array(mapped_items);

    let diskon_dec = match diskon_nominal {
        Some(d) => parse_non_negative_decimal(d, "Diskon transaksi")?,
        None => rust_decimal::Decimal::ZERO,
    };

    check_cashier_discount_limit(
        actor_role,
        state.max_cashier_discount_percent,
        gross_subtotal,
        total_item_discount + diskon_dec,
    )?;

    let total_cek: rust_decimal::Decimal =
        sqlx::query_scalar("SELECT fn_hitung_total_belanja($1::jsonb, $2::numeric)")
            .bind(&items_json)
            .bind(diskon_dec)
            .fetch_one(&state.db)
            .await
            .map_err(|e| {
                state.metrics.inc_db_error();
                tracing::error!("Gagal menghitung total belanja via fn_hitung_total_belanja: {}", e);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Gagal menghitung total belanja.".to_string(),
                )
            })?;

    if total_cek <= rust_decimal::Decimal::ZERO {
        return Err((
            StatusCode::BAD_REQUEST,
            "Total transaksi harus lebih besar dari nol.".to_string(),
        ));
    }

    Ok(PreparedCheckout {
        items_json,
        diskon_dec,
        total_cek,
        stock_requirements,
        has_adhoc_items,
    })
}

// 4. CHECKOUT TRANSAKSI KASIR
// Dijalankan dengan memanggil Stored Procedure PostgreSQL: "CALL sp_proses_checkout_kasir(...)"
// Prosedur ini otomatis memicu Trigger pemotongan stok, trigger update omzet, validasi Function stok, dan pencatatan audit.
pub async fn checkout_pos(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CheckoutRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return err;
    }

    let owner_id = claims.owner_id;
    let user_id = claims.user_id;
    let _kasir_nama = claims.sub.clone();

    if let Err(err) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return err;
    }

    if let Err((status, msg)) = ensure_pos_ready_for_checkout(&state, &claims, payload.unit_id).await {
        return (
            status,
            Json(ApiResponse::<TransaksiModel> {
                status: "error".to_string(),
                message: msg,
                data: None,
            }),
        )
            .into_response();
    }

    let prepared = match prepare_checkout_items(
        &state,
        owner_id,
        payload.unit_id,
        &claims.role,
        &payload.items,
        payload.diskon_nominal,
        true,
    )
    .await
    {
        Ok(p) => p,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<TransaksiModel> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // Panggil Stored Procedure tunggal di PostgreSQL:
    // Stored Procedure di dalam database otomatis memanggil:
    // - Function fn_cek_ketersediaan_stok
    // - Function fn_hitung_total_belanja
    // - Trigger trg_kurangi_stok_inventaris
    // - Trigger trg_update_omzet_unit
    let catatan_transaksi = payload.notes.clone().or_else(|| payload.keterangan.clone());
    let operation_mode = payload
        .operation_mode
        .clone()
        .unwrap_or_else(|| "fleksibel".to_string());
    let items_json = prepared.items_json;
    let diskon_dec = prepared.diskon_dec;

    let result: Result<
        (
            Option<i32>,
            Option<rust_decimal::Decimal>,
            Option<String>,
            Option<String>,
        ),
        sqlx::Error,
    > = sqlx::query_as(
        "CALL sp_proses_checkout_kasir($1, $2, $3, $4, $5, $6, $7, $8, NULL, NULL, NULL, NULL)",
    )
    .bind(payload.unit_id as i32)
    .bind(user_id as i32)
    .bind(&payload.metode_pembayaran)
    .bind(items_json)
    .bind(&payload.customer_name)
    .bind(&catatan_transaksi)
    .bind(&operation_mode)
    .bind(diskon_dec)
    .fetch_one(&state.db)
    .await;

    match result {
        Ok((trx_id_opt, total_opt, status_opt, pesan_opt)) => {
            let status_str = status_opt.unwrap_or_else(|| "error".to_string());
            let pesan_str = pesan_opt.unwrap_or_else(|| "Terjadi kesalahan sistem.".to_string());

            if status_str == "error" {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(ApiResponse::<TransaksiModel> {
                        status: "error".to_string(),
                        message: pesan_str,
                        data: None,
                    }),
                )
                    .into_response();
            }

            let trx_id = trx_id_opt.unwrap_or(0) as i64;
            use rust_decimal::prelude::ToPrimitive;
            let total_belanja = total_opt.and_then(|d| d.to_f64()).unwrap_or(0.0);
            let waktu_transaksi = Local::now().format("%Y-%m-%d %H:%M").to_string();

            if prepared.has_adhoc_items {
                let _ = sqlx::query(
                    "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
                     VALUES ($1, $2, $3, 'Checkout Item Ad-Hoc', 'POS', $4, $5, now())",
                )
                .bind(owner_id as i32)
                .bind(&claims.sub)
                .bind(&claims.role)
                .bind(format!("Transaksi #{}", trx_id))
                .bind(format!(
                    "Transaksi POS #{} di unit #{} mengandung item ad-hoc non-katalog (total Rp {:.0}).",
                    trx_id, payload.unit_id, total_belanja
                ))
                .execute(&state.db)
                .await;
            }

            // Ambil nama unit usaha dari PostgreSQL
            let nama_unit: String = sqlx::query_scalar(
                "SELECT nama FROM business_units WHERE id = $1 AND owner_id = $2",
            )
            .bind(payload.unit_id as i32)
            .bind(owner_id as i32)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten()
            .unwrap_or_else(|| "Unit Usaha".to_string());

            let new_trx = TransaksiModel {
                id: trx_id,
                owner_id,
                unit_id: payload.unit_id,
                nama_unit,
                tanggal: waktu_transaksi,
                jenis: JenisTransaksi::Pemasukan,
                kategori: "Penjualan POS".to_string(),
                jumlah: total_belanja,
                keterangan: payload.keterangan.unwrap_or_else(|| {
                    format!("Order POS #{} - {}", trx_id, payload.metode_pembayaran)
                }),
                metode_pembayaran: Some(payload.metode_pembayaran),
                items: None,
            };

            (
                StatusCode::CREATED,
                Json(ApiResponse::<TransaksiModel> {
                    status: "success".to_string(),
                    message:
                        "Transaksi berhasil diproses via Stored Procedure & Trigger PostgreSQL."
                            .to_string(),
                    data: Some(new_trx),
                }),
            )
                .into_response()
        }
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memanggil sp_proses_checkout_kasir unit #{}: {}", payload.unit_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<TransaksiModel> {
                    status: "error".to_string(),
                    message: "Gagal memproses transaksi checkout. Silakan coba lagi.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// 5. RIWAYAT TRANSAKSI (Membaca langsung dari PostgreSQL transactions & business_units)
pub async fn list_transaksi(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(query): Query<TransaksiQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;

    if let Some(uid) = query.unit_id {
        if let Err(err) = ensure_unit_access(&state, &claims, uid).await {
            return err;
        }
    }
    let scoped_ids =
        if query.unit_id.is_none() && claims.role != "owner" {
            match accessible_unit_ids(&state, &claims).await {
                Ok(ids) => Some(ids),
                Err(err) => return err,
            }
        } else {
            None
        };

    let (pos_filter, cash_filter, scoped_bind) = if let Some(uid) = query.unit_id {
        (
            "u.owner_id = $1 AND t.unit_id = $2".to_string(),
            "u.owner_id = $1 AND c.unit_id = $2".to_string(),
            Some(uid as i32),
        )
    } else if scoped_ids.is_some() {
        (
            "u.owner_id = $1 AND t.unit_id = ANY($2)".to_string(),
            "u.owner_id = $1 AND c.unit_id = ANY($2)".to_string(),
            None,
        )
    } else {
        (
            "u.owner_id = $1".to_string(),
            "u.owner_id = $1".to_string(),
            None,
        )
    };

    let union_sql = format!(
        "SELECT t.id, u.owner_id, t.unit_id, u.nama AS nama_unit, t.tanggal,
                'pemasukan'::text AS jenis, 'Penjualan POS'::text AS kategori,
                t.total AS jumlah, t.metode_bayar AS metode, 'pos'::text AS sumber,
                t.status::text AS status
         FROM transactions t
         JOIN business_units u ON u.id = t.unit_id
         WHERE {pos_filter}
         UNION ALL
         SELECT c.id, u.owner_id, c.unit_id, u.nama AS nama_unit, c.tanggal::timestamp,
                CASE WHEN lower(c.jenis) = 'masuk' THEN 'pemasukan' ELSE 'pengeluaran' END AS jenis,
                c.kategori, c.jumlah, 'Manual'::text AS metode, 'cash'::text AS sumber,
                NULL::text AS status
         FROM cash_flows c
         JOIN business_units u ON u.id = c.unit_id
         WHERE {cash_filter}"
    );

    let jenis_filter = match query.jenis.as_deref() {
        Some(j) if j.eq_ignore_ascii_case("pemasukan") => " WHERE jenis = 'pemasukan'",
        Some(j) if j.eq_ignore_ascii_case("pengeluaran") => " WHERE jenis = 'pengeluaran'",
        _ => "",
    };

    let offset = query.offset.unwrap_or(0).max(0);
    let limit = query.limit.filter(|l| *l > 0).unwrap_or(500).min(500);
    let scope_bind = scoped_bind.is_some() || scoped_ids.is_some();
    let (limit_idx, offset_idx) = if scope_bind { (3, 4) } else { (2, 3) };

    let count_sql = format!("SELECT COUNT(*) FROM ({union_sql}) AS g{jenis_filter}");
    let mut count_q = sqlx::query_scalar::<_, i64>(&count_sql).bind(owner_id as i32);
    if let Some(uid) = scoped_bind {
        count_q = count_q.bind(uid);
    } else if let Some(ids) = &scoped_ids {
        count_q = count_q.bind(ids);
    }
    let total = count_q.fetch_one(&state.db).await.unwrap_or(0);

    let data_sql = format!(
        "SELECT id, owner_id, unit_id, nama_unit, tanggal, jenis, kategori, jumlah, metode, sumber, status
         FROM ({union_sql}) AS g{jenis_filter}
         ORDER BY tanggal DESC, id DESC, sumber ASC
         LIMIT ${limit_idx} OFFSET ${offset_idx}"
    );
    let mut data_q = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            i32,
            String,
            chrono::NaiveDateTime,
            String,
            String,
            rust_decimal::Decimal,
            String,
            String,
            Option<String>,
        ),
    >(&data_sql)
    .bind(owner_id as i32);
    if let Some(uid) = scoped_bind {
        data_q = data_q.bind(uid);
    } else if let Some(ids) = &scoped_ids {
        data_q = data_q.bind(ids);
    }
    let rows = data_q.bind(limit).bind(offset).fetch_all(&state.db).await;

    use rust_decimal::prelude::ToPrimitive;
    let hasil: Vec<TransaksiModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| {
                let jenis = if r.5.eq_ignore_ascii_case("pemasukan") {
                    JenisTransaksi::Pemasukan
                } else {
                    JenisTransaksi::Pengeluaran
                };
                let keterangan = if r.9 == "pos" {
                    format!(
                        "Transaksi Kasir #{} ({})",
                        r.0,
                        r.10.clone().unwrap_or_default()
                    )
                } else {
                    "Transaksi Manual".to_string()
                };
                TransaksiModel {
                    id: r.0 as i64,
                    owner_id: r.1 as i64,
                    unit_id: r.2 as i64,
                    nama_unit: r.3,
                    tanggal: r.4.format("%Y-%m-%d %H:%M").to_string(),
                    jenis,
                    kategori: r.6,
                    jumlah: r.7.to_f64().unwrap_or(0.0),
                    keterangan,
                    metode_pembayaran: Some(r.8),
                    items: None,
                }
            })
            .collect(),
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengambil riwayat transaksi dari PostgreSQL: {}", e);
            Vec::new()
        }
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<PaginatedResponse<TransaksiModel>> {
            status: "success".to_string(),
            message: format!("Berhasil mengambil {} transaksi.", hasil.len()),
            data: Some(PaginatedResponse {
                items: hasil,
                total,
                limit,
                offset,
            }),
        }),
    )
        .into_response()
}

// 5b. DETAIL TRANSAKSI (item, refund, dan sisa yang dapat direfund)
pub async fn get_transaksi_detail(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    use rust_decimal::prelude::ToPrimitive;

    let header = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            String,
            chrono::NaiveDateTime,
            rust_decimal::Decimal,
            String,
            String,
            Option<String>,
            Option<String>,
        ),
    >(
        "SELECT t.id, t.unit_id, u.nama, t.tanggal, t.total, t.metode_bayar, t.status,
                t.customer_name, t.notes
         FROM transactions t
         JOIN business_units u ON u.id = t.unit_id
         WHERE t.id = $1 AND u.owner_id = $2",
    )
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let Some(header) = header else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<TransaksiDetailModel> {
                status: "error".to_string(),
                message: "Transaksi tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };
    if let Err(err) = ensure_unit_access(&state, &claims, header.1 as i64).await {
        return err;
    }

    let item_rows = sqlx::query_as::<
        _,
        (
            i32,
            Option<i32>,
            String,
            String,
            i32,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            i64,
        ),
    >(
        "SELECT ti.id, ti.product_id, COALESCE(ti.item_name, '-'),
                COALESCE(ti.item_type, 'barang'), ti.qty, ti.harga_satuan, ti.subtotal,
                COALESCE((SELECT SUM(ri.qty) FROM transaction_refund_items ri
                          WHERE ri.transaction_item_id = ti.id), 0)::bigint
         FROM transaction_items ti
         WHERE ti.trx_id = $1
         ORDER BY ti.id ASC",
    )
    .bind(id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let items: Vec<TransaksiItemDetailModel> = item_rows
        .into_iter()
        .map(|r| {
            let refunded = r.7.max(0) as i32;
            TransaksiItemDetailModel {
                id: r.0 as i64,
                product_id: r.1.map(|v| v as i64),
                item_name: r.2,
                item_type: r.3,
                qty: r.4,
                harga_satuan: r.5.to_f64().unwrap_or_default(),
                subtotal: r.6.to_f64().unwrap_or_default(),
                refunded_qty: refunded,
                refundable_qty: (r.4 - refunded).max(0),
            }
        })
        .collect();

    let refund_rows = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            String,
            String,
            rust_decimal::Decimal,
            String,
            chrono::NaiveDateTime,
        ),
    >(
        "SELECT id, transaction_id, jenis, alasan, jumlah, aktor, created_at
         FROM transaction_refunds WHERE transaction_id = $1 ORDER BY id ASC",
    )
    .bind(id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let refund_item_rows = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            Option<i32>,
            String,
            String,
            rust_decimal::Decimal,
            i32,
            rust_decimal::Decimal,
        ),
    >(
        "SELECT ri.refund_id, ri.transaction_item_id, ri.product_id, ri.item_name,
                ri.item_type, ri.harga_beli_saat_refund, ri.qty, ri.jumlah
         FROM transaction_refund_items ri
         JOIN transaction_refunds r ON r.id = ri.refund_id
         WHERE r.transaction_id = $1 ORDER BY ri.id ASC",
    )
    .bind(id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut items_by_refund: std::collections::HashMap<i32, Vec<RefundItemModel>> =
        std::collections::HashMap::new();
    for row in refund_item_rows {
        items_by_refund
            .entry(row.0)
            .or_default()
            .push(RefundItemModel {
                transaction_item_id: row.1 as i64,
                product_id: row.2.map(|v| v as i64),
                item_name: row.3,
                item_type: row.4,
                qty: row.6,
                jumlah: row.7.to_f64().unwrap_or_default(),
            });
    }

    let refunded_total: f64 = refund_rows
        .iter()
        .map(|r| r.4.to_f64().unwrap_or_default())
        .sum();
    let refunds: Vec<RefundModel> = refund_rows
        .into_iter()
        .map(|r| RefundModel {
            id: r.0 as i64,
            transaction_id: r.1 as i64,
            unit_id: header.1 as i64,
            jenis: r.2,
            alasan: r.3,
            jumlah: r.4.to_f64().unwrap_or_default(),
            aktor: r.5,
            created_at: r.6.format("%Y-%m-%d %H:%M").to_string(),
            items: items_by_refund.remove(&r.0).unwrap_or_default(),
        })
        .collect();

    let total = header.4.to_f64().unwrap_or_default();
    let detail = TransaksiDetailModel {
        id: header.0 as i64,
        owner_id: claims.owner_id,
        unit_id: header.1 as i64,
        nama_unit: header.2,
        tanggal: header.3.format("%Y-%m-%d %H:%M").to_string(),
        total,
        metode_bayar: header.5,
        status: header.6,
        customer_name: header.7,
        notes: header.8,
        items,
        refunds,
        refunded_total: bulatkan_dua(refunded_total),
        refundable_total: bulatkan_dua((total - refunded_total).max(0.0)),
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<TransaksiDetailModel> {
            status: "success".to_string(),
            message: "Detail transaksi berhasil dimuat.".to_string(),
            data: Some(detail),
        }),
    )
        .into_response()
}

// 5c. REFUND / VOID TRANSAKSI (atomic, idempoten per transaksi, tanpa menghapus transaksi asli)
pub async fn refund_transaksi(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
    Json(payload): Json<RefundTransaksiRequest>,
) -> impl IntoResponse {
    use rust_decimal::prelude::ToPrimitive;
    use std::collections::{HashMap, HashSet};

    if !["owner", "manager"].contains(&claims.role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<RefundModel> {
                status: "error".to_string(),
                message: "Hanya Owner atau Manager yang berwenang melakukan refund.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let alasan = payload.alasan.trim().to_string();
    let idempotency_key = payload.idempotency_key.trim().to_string();
    if idempotency_key.is_empty() || idempotency_key.len() > 80 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<RefundModel> {
                status: "error".to_string(),
                message: "Idempotency key refund wajib diisi dan maksimal 80 karakter.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if alasan.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<RefundModel> {
                status: "error".to_string(),
                message: "Alasan refund wajib diisi.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let header = sqlx::query_as::<_, (i32, rust_decimal::Decimal, String)>(
        "SELECT t.unit_id, t.total, t.status
         FROM transactions t JOIN business_units u ON u.id = t.unit_id
         WHERE t.id = $1 AND u.owner_id = $2",
    )
    .bind(id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);
    let Some((unit_id, _, _)) = header else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<RefundModel> {
                status: "error".to_string(),
                message: "Transaksi tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };
    if let Err(err) = ensure_unit_access(&state, &claims, unit_id as i64).await {
        return err;
    }

    let result: Result<RefundModel, (StatusCode, String)> = async {
        let mut tx = state
            .db
            .begin()
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        let (unit_id, total_dec, status, metode_bayar, trx_tanggal, trx_periode): (
            i32,
            rust_decimal::Decimal,
            String,
            String,
            chrono::NaiveDateTime,
            String,
        ) = sqlx::query_as(
            "SELECT t.unit_id, t.total, t.status, t.metode_bayar, t.tanggal,
                    to_char(COALESCE(t.tanggal, now()), 'YYYY-MM')
             FROM transactions t
             WHERE t.id = $1 FOR UPDATE",
        )
        .bind(id as i32)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if status != "selesai" {
            return Err((
                StatusCode::CONFLICT,
                "Hanya transaksi berstatus selesai yang dapat direfund.".to_string(),
            ));
        }
        let existing_refund = sqlx::query_as::<
            _,
            (
                i32,
                String,
                String,
                rust_decimal::Decimal,
                String,
                chrono::NaiveDateTime,
            ),
        >(
            "SELECT id, jenis, alasan, jumlah, aktor, created_at
             FROM transaction_refunds
             WHERE transaction_id = $1 AND idempotency_key = $2",
        )
        .bind(id as i32)
        .bind(&idempotency_key)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if let Some(existing) = existing_refund {
            let existing_items = sqlx::query_as::<
                _,
                (i32, Option<i32>, String, String, i32, rust_decimal::Decimal),
            >(
                "SELECT transaction_item_id, product_id, item_name, item_type, qty, jumlah
                 FROM transaction_refund_items WHERE refund_id = $1 ORDER BY id ASC",
            )
            .bind(existing.0)
            .fetch_all(&mut *tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            tx.commit()
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
            return Ok(RefundModel {
                id: existing.0 as i64,
                transaction_id: id,
                unit_id: unit_id as i64,
                jenis: existing.1,
                alasan: existing.2,
                jumlah: existing.3.to_f64().unwrap_or_default(),
                aktor: existing.4,
                created_at: existing.5.format("%Y-%m-%d %H:%M").to_string(),
                items: existing_items
                    .into_iter()
                    .map(|row| RefundItemModel {
                        transaction_item_id: row.0 as i64,
                        product_id: row.1.map(|v| v as i64),
                        item_name: row.2,
                        item_type: row.3,
                        qty: row.4,
                        jumlah: row.5.to_f64().unwrap_or_default(),
                    })
                    .collect(),
            });
        }

        let already_refunded: rust_decimal::Decimal = sqlx::query_scalar(
            "SELECT COALESCE(SUM(jumlah), 0) FROM transaction_refunds WHERE transaction_id = $1",
        )
        .bind(id as i32)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        let already = already_refunded;
        if already >= total_dec {
            return Err((
                StatusCode::CONFLICT,
                "Transaksi sudah direfund penuh.".to_string(),
            ));
        }

        let item_rows = sqlx::query_as::<
            _,
            (
                i32,
                Option<i32>,
                String,
                String,
                i32,
                rust_decimal::Decimal,
                rust_decimal::Decimal,
                rust_decimal::Decimal,
                i64,
            ),
        >(
            "SELECT ti.id, ti.product_id, COALESCE(ti.item_name, '-'),
                    COALESCE(ti.item_type, 'barang'), ti.qty, ti.harga_satuan, ti.subtotal,
                    COALESCE(ti.harga_beli_saat_transaksi, 0), COALESCE((SELECT SUM(ri.qty) FROM transaction_refund_items ri
                              WHERE ri.transaction_item_id = ti.id), 0)::bigint
             FROM transaction_items ti
             WHERE ti.trx_id = $1
             ORDER BY ti.id ASC
             FOR UPDATE OF ti",
        )
        .bind(id as i32)
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if item_rows.is_empty() {
            return Err((
                StatusCode::CONFLICT,
                "Transaksi tidak memiliki item untuk direfund.".to_string(),
            ));
        }

        let mut request_qty: HashMap<i32, i32> = HashMap::new();
        if payload.void {
            for row in &item_rows {
                let sisa = row.4 - row.8.max(0) as i32;
                if sisa > 0 {
                    request_qty.insert(row.0, sisa);
                }
            }
        } else {
            if payload.items.is_empty() {
                return Err((
                    StatusCode::BAD_REQUEST,
                    "Pilih minimal satu item untuk direfund.".to_string(),
                ));
            }
            let mut seen = HashSet::new();
            for item in &payload.items {
                if !seen.insert(item.transaction_item_id) {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        "Item refund duplikat dalam satu permintaan.".to_string(),
                    ));
                }
                if item.qty <= 0 {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        "Jumlah refund per item harus lebih besar dari nol.".to_string(),
                    ));
                }
                request_qty.insert(item.transaction_item_id as i32, item.qty);
            }
        }
        if request_qty.is_empty() {
            return Err((
                StatusCode::CONFLICT,
                "Tidak ada item yang masih dapat direfund.".to_string(),
            ));
        }

        let known_item_ids: HashSet<i32> = item_rows.iter().map(|r| r.0).collect();
        for req_item_id in request_qty.keys() {
            if !known_item_ids.contains(req_item_id) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Item transaksi ID #{} tidak ditemukan pada transaksi ini.",
                        req_item_id
                    ),
                ));
            }
        }

        let sum_subtotal: rust_decimal::Decimal = item_rows
            .iter()
            .map(|r| r.6)
            .sum();
        let faktor = if sum_subtotal > rust_decimal::Decimal::ZERO {
            (total_dec / sum_subtotal).min(rust_decimal::Decimal::ONE)
        } else {
            rust_decimal::Decimal::ONE
        };

        let mut total_refund = rust_decimal::Decimal::ZERO;
        let mut rencana: Vec<(i32, Option<i32>, String, String, i32, rust_decimal::Decimal, rust_decimal::Decimal)> = Vec::new();
        for row in &item_rows {
            let Some(qty) = request_qty.get(&row.0).copied() else {
                continue;
            };
            let refunded = row.8.max(0) as i32;
            let sisa = row.4 - refunded;
            if qty > sisa {
                return Err((
                    StatusCode::BAD_REQUEST,
                    format!(
                        "Jumlah refund item '{}' melebihi sisa yang dapat direfund ({}).",
                        row.2, sisa
                    ),
                ));
            }
            let nilai = hitung_nilai_refund(row.6, row.4, qty, faktor);
            if nilai <= rust_decimal::Decimal::ZERO {
                if row.3.eq_ignore_ascii_case("barang") && row.1.is_some() {
                    rencana.push((row.0, row.1, row.2.clone(), row.3.clone(), qty, nilai, row.7));
                }
                continue;
            }
            total_refund += nilai;
            rencana.push((row.0, row.1, row.2.clone(), row.3.clone(), qty, nilai, row.7));
        }

        if payload.void {
            let seluruh_sisa_terpilih = item_rows.iter().all(|row| {
                let sisa = row.4 - row.8.max(0) as i32;
                sisa <= 0 || request_qty.get(&row.0).copied().unwrap_or(0) == sisa
            });
            if seluruh_sisa_terpilih {
                let target = (total_dec - already).max(rust_decimal::Decimal::ZERO);
                let nilai_vec: Vec<rust_decimal::Decimal> = rencana.iter().map(|r| r.5).collect();
                let adjusted = distribusi_void(nilai_vec, target);
                for (item, nilai) in rencana.iter_mut().zip(adjusted) {
                    item.5 = nilai;
                }
                total_refund = rencana.iter().map(|r| r.5).sum();
            }
        }
        if !refund_masih_boleh(total_dec, already, total_refund) {
            return Err((
                StatusCode::BAD_REQUEST,
                "Total refund melebihi nilai transaksi yang belum direfund.".to_string(),
            ));
        }

        let jumlah_dec = total_refund;
        let (refund_id, created_at): (i32, chrono::NaiveDateTime) = sqlx::query_as(
            "            INSERT INTO transaction_refunds
             (transaction_id, owner_id, unit_id, idempotency_key, jenis, status, alasan, jumlah, aktor_id, aktor)
             VALUES ($1, $2, $3, $4, $5, 'selesai', $6, $7, $8, $9)
             RETURNING id, created_at",
        )
        .bind(id as i32)
        .bind(claims.owner_id as i32)
        .bind(unit_id)
        .bind(&idempotency_key)
        .bind(if payload.void { "void" } else { "refund" })
        .bind(&alasan)
        .bind(jumlah_dec)
        .bind(claims.user_id as i32)
        .bind(&claims.sub)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        let mut refund_items = Vec::new();
        for (item_id, product_id, item_name, item_type, qty, nilai, harga_beli) in rencana {
            let nilai_dec = nilai;
            sqlx::query(
                "INSERT INTO transaction_refund_items
                 (refund_id, transaction_item_id, product_id, item_name, item_type, harga_beli_saat_refund, qty, jumlah)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(refund_id)
            .bind(item_id)
            .bind(product_id)
            .bind(&item_name)
            .bind(&item_type)
            .bind(harga_beli)
            .bind(qty)
            .bind(nilai_dec)
            .execute(&mut *tx)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

            if item_type.eq_ignore_ascii_case("barang") {
                if let Some(pid) = product_id.filter(|v| *v > 0) {
                    let inv_id: i32 = sqlx::query_scalar(
                        "INSERT INTO inventories (unit_id, product_id, qty, min_stock)
                         VALUES ($1, $2, $3, 5)
                         ON CONFLICT (unit_id, product_id)
                         DO UPDATE SET qty = inventories.qty + EXCLUDED.qty
                         RETURNING id",
                    )
                    .bind(unit_id)
                    .bind(pid)
                    .bind(qty)
                    .fetch_one(&mut *tx)
                    .await
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                    sqlx::query(
                        "INSERT INTO stock_movements
                         (inventory_id, tipe, qty, tanggal, unit_tujuan_id, dicatat_oleh,
                          status, waktu_terima, created_at)
                         VALUES ($1, 'masuk', $2, now(), $3, $4, 'diterima', now(), now())",
                    )
                    .bind(inv_id)
                    .bind(qty)
                    .bind(unit_id)
                    .bind(claims.user_id as i32)
                    .execute(&mut *tx)
                    .await
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                }
            }

            if payload.void && item_type.eq_ignore_ascii_case("rental") {
                let cancelled_rentals: Vec<(Option<i32>, i32)> = sqlx::query_as(
                    "UPDATE rental_service_orders
                     SET status = 'cancelled', actual_end_time = now()
                     WHERE trx_id = $1
                       AND order_type = 'rental'
                       AND status IN ('active', 'overdue')
                       AND ($2::INT IS NULL OR product_id = $2)
                     RETURNING product_id, qty",
                )
                .bind(id as i32)
                .bind(product_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

                for (r_pid, r_qty) in cancelled_rentals {
                    if let Some(pid) = r_pid.filter(|v| *v > 0) {
                        if r_qty > 0 {
                            let inv_id: i32 = sqlx::query_scalar(
                                "INSERT INTO inventories (unit_id, product_id, qty, min_stock)
                                 VALUES ($1, $2, $3, 5)
                                 ON CONFLICT (unit_id, product_id)
                                 DO UPDATE SET qty = inventories.qty + EXCLUDED.qty
                                 RETURNING id",
                            )
                            .bind(unit_id)
                            .bind(pid)
                            .bind(r_qty)
                            .fetch_one(&mut *tx)
                            .await
                            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                            sqlx::query(
                                "INSERT INTO stock_movements
                                 (inventory_id, tipe, qty, tanggal, unit_tujuan_id, dicatat_oleh,
                                  status, waktu_terima, created_at)
                                 VALUES ($1, 'masuk', $2, now(), $3, $4, 'diterima', now(), now())",
                            )
                            .bind(inv_id)
                            .bind(r_qty)
                            .bind(unit_id)
                            .bind(claims.user_id as i32)
                            .execute(&mut *tx)
                            .await
                            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                        }
                    }
                }
            }

            refund_items.push(RefundItemModel {
                transaction_item_id: item_id as i64,
                product_id: product_id.map(|v| v as i64),
                item_name,
                item_type,
                qty,
                jumlah: nilai.to_f64().unwrap_or_default(),
            });
        }

        // Kurangi omzet bulan berjalan unit usaha bila masih dalam periode bulan yang sama
        sqlx::query(
            "UPDATE business_units
             SET pendapatan_bulan_ini = GREATEST(COALESCE(pendapatan_bulan_ini, 0) - $1, 0)
             WHERE id = $2 AND COALESCE(periode_omzet, '') = $3",
        )
        .bind(total_refund)
        .bind(unit_id)
        .bind(&trx_periode)
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        // Sesuaikan counter penjualan shift kasir aktif jika transaksi berasal dari shift yang masih terbuka
        let metode_lower = metode_bayar.to_lowercase();
        let is_tunai = metode_lower.contains("tunai") || metode_lower.contains("cash");
        sqlx::query(
            "UPDATE cashier_shifts
             SET total_penjualan_tunai = GREATEST(
                     total_penjualan_tunai - CASE WHEN $2 THEN $1 ELSE 0 END, 0
                 ),
                 total_penjualan_non_tunai = GREATEST(
                     total_penjualan_non_tunai - CASE WHEN NOT $2 THEN $1 ELSE 0 END, 0
                 )
             WHERE unit_id = $3 AND status = 'open' AND waktu_buka <= $4",
        )
        .bind(total_refund)
        .bind(is_tunai)
        .bind(unit_id)
        .bind(trx_tanggal)
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        sqlx::query(
            "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail)
             VALUES ($1, $2, $3, $4, 'POS', $5, $6)",
        )
        .bind(claims.owner_id as i32)
        .bind(&claims.sub)
        .bind(&claims.role)
        .bind(if payload.void {
            "Void transaksi"
        } else {
            "Refund transaksi"
        })
        .bind(format!("Transaksi #{}", id))
        .bind(format!(
            "{} senilai {} dengan alasan: {}",
            if payload.void { "Void" } else { "Refund" },
            total_refund,
            alasan
        ))
        .execute(&mut *tx)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        tx.commit()
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

        Ok(RefundModel {
            id: refund_id as i64,
            transaction_id: id,
            unit_id: unit_id as i64,
            jenis: if payload.void { "void" } else { "refund" }.to_string(),
            alasan,
            jumlah: total_refund.to_f64().unwrap_or_default(),
            aktor: claims.sub.clone(),
            created_at: created_at.format("%Y-%m-%d %H:%M").to_string(),
            items: refund_items,
        })
    }
    .await;

    match result {
        Ok(refund) => (
            StatusCode::CREATED,
            Json(ApiResponse::<RefundModel> {
                status: "success".to_string(),
                message: "Refund berhasil diproses dan transaksi asli tetap tersimpan.".to_string(),
                data: Some(refund),
            }),
        )
            .into_response(),
        Err((status, message)) => {
            let safe_message = if status == StatusCode::INTERNAL_SERVER_ERROR {
                state.metrics.inc_db_error();
                tracing::error!("Gagal memproses refund transaksi #{}: {}", id, message);
                "Gagal memproses refund transaksi. Silakan coba lagi.".to_string()
            } else {
                message
            };
            (
                status,
                Json(ApiResponse::<RefundModel> {
                    status: "error".to_string(),
                    message: safe_message,
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// 6. CATAT TRANSAKSI MANUAL (Pemasukan / Pengeluaran Umum)
pub async fn create_transaksi_manual(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreateTransaksiManualRequest>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let aktor_nama = claims.sub.clone();
    let aktor_role = claims.role.clone();

    // Hanya pemilik/manajer yang boleh mencatat mutasi keuangan manual.
    if !["owner", "manager"].contains(&aktor_role.as_str()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<TransaksiModel> {
                status: "error".to_string(),
                message: "Role Anda tidak berwenang mencatat transaksi keuangan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if !(payload.jumlah.is_finite() && payload.jumlah > 0.0) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<TransaksiModel> {
                status: "error".to_string(),
                message: "Jumlah transaksi harus lebih besar dari 0.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if payload.kategori.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<TransaksiModel> {
                status: "error".to_string(),
                message: "Kategori transaksi wajib diisi.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if let Err(err) = ensure_unit_access(&state, &claims, payload.unit_id).await {
        return err;
    }

    // Validasi kepemilikan unit & ambil namanya langsung dari database.
    let nama_unit: Option<String> =
        sqlx::query_scalar("SELECT nama FROM business_units WHERE id = $1 AND owner_id = $2")
            .bind(payload.unit_id as i32)
            .bind(owner_id as i32)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None);

    let Some(nama_unit) = nama_unit else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<TransaksiModel> {
                status: "error".to_string(),
                message: "Unit usaha tidak ditemukan atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    let jenis_str = match payload.jenis {
        JenisTransaksi::Pemasukan => "masuk",
        JenisTransaksi::Pengeluaran => "keluar",
    };
    let jumlah_dec = match parse_non_negative_decimal(payload.jumlah, "Nominal transaksi") {
        Ok(d) if d > rust_decimal::Decimal::ZERO => d,
        Ok(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<TransaksiModel> {
                    status: "error".to_string(),
                    message: "Nominal transaksi harus lebih besar dari nol.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<TransaksiModel> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let mut tx = match state.db.begin().await {
        Ok(t) => t,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi manual: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<TransaksiModel> {
                    status: "error".to_string(),
                    message: "Gagal memulai penyimpanan transaksi manual.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // Simpan permanen ke cash_flows
    let inserted: Result<(i32, chrono::NaiveDateTime), sqlx::Error> = sqlx::query_as(
        "INSERT INTO cash_flows (unit_id, tanggal, jenis, kategori, jumlah)
         VALUES ($1, CURRENT_DATE, $2, $3, $4)
         RETURNING id, created_at",
    )
    .bind(payload.unit_id as i32)
    .bind(jenis_str)
    .bind(payload.kategori.trim())
    .bind(jumlah_dec)
    .fetch_one(&mut *tx)
    .await;

    let (new_id, created_at) = match inserted {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal menyimpan cash_flow manual: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<TransaksiModel> {
                    status: "error".to_string(),
                    message: "Gagal menyimpan transaksi manual.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // Sinkronkan agregat keuangan unit usaha dengan pengecekan periode bulan berjalan
    let is_masuk = jenis_str == "masuk";
    let _ = sqlx::query(
        "UPDATE business_units
         SET
             pendapatan_bulan_ini = CASE
                 WHEN COALESCE(periode_omzet, '') = to_char(CURRENT_DATE, 'YYYY-MM')
                     THEN COALESCE(pendapatan_bulan_ini, 0) + CASE WHEN $1 THEN $2 ELSE 0 END
                 ELSE CASE WHEN $1 THEN $2 ELSE 0 END
             END,
             pengeluaran_bulan_ini = CASE
                 WHEN COALESCE(periode_omzet, '') = to_char(CURRENT_DATE, 'YYYY-MM')
                     THEN COALESCE(pengeluaran_bulan_ini, 0) + CASE WHEN NOT $1 THEN $2 ELSE 0 END
                 ELSE CASE WHEN NOT $1 THEN $2 ELSE 0 END
             END,
             periode_omzet = to_char(CURRENT_DATE, 'YYYY-MM')
         WHERE id = $3",
    )
    .bind(is_masuk)
    .bind(jumlah_dec)
    .bind(payload.unit_id as i32)
    .execute(&mut *tx)
    .await;

    // Audit log permanen
    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, $4, 'Keuangan', $5, $6, now())",
    )
    .bind(owner_id as i32)
    .bind(&aktor_nama)
    .bind(&aktor_role)
    .bind(format!("Catat Transaksi {:?}", payload.jenis))
    .bind(&nama_unit)
    .bind(format!(
        "Transaksi #{} senilai Rp {:.0}",
        new_id, payload.jumlah
    ))
    .execute(&mut *tx)
    .await;

    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit transaksi manual: {}", e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<TransaksiModel> {
                status: "error".to_string(),
                message: "Gagal menyimpan transaksi manual.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let new_trx = TransaksiModel {
        id: new_id as i64,
        owner_id,
        unit_id: payload.unit_id,
        nama_unit,
        tanggal: created_at.format("%Y-%m-%d %H:%M").to_string(),
        jenis: payload.jenis,
        kategori: payload.kategori,
        jumlah: payload.jumlah,
        keterangan: if payload.keterangan.trim().is_empty() {
            "Transaksi Manual".to_string()
        } else {
            payload.keterangan
        },
        metode_pembayaran: Some("Manual".to_string()),
        items: None,
    };

    (
        StatusCode::CREATED,
        Json(ApiResponse::<TransaksiModel> {
            status: "success".to_string(),
            message: "Transaksi berhasil dicatat dan keuangan unit usaha telah disinkronkan."
                .to_string(),
            data: Some(new_trx),
        }),
    )
        .into_response()
}

// ==================== LIFECYCLE RENTAL & JASA HANDLERS ====================

// 7. DAFTAR PESANAN RENTAL & JASA AKTIF / BERJALAN
pub async fn list_active_orders(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(query): Query<TransaksiQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;

    #[derive(sqlx::FromRow)]
    struct OrderDbRow {
        id: i32,
        trx_id: i32,
        unit_id: i32,
        product_id: Option<i32>,
        item_name: String,
        order_type: String,
        customer_name: Option<String>,
        start_time: chrono::NaiveDateTime,
        expected_end_time: chrono::NaiveDateTime,
        actual_end_time: Option<chrono::NaiveDateTime>,
        duration: i32,
        duration_unit: String,
        qty: i32,
        status: String,
        assigned_staff: Option<String>,
        deposit_amount: Option<rust_decimal::Decimal>,
        penalty_fee: Option<rust_decimal::Decimal>,
        notes: Option<String>,
        is_overdue: bool,
    }

    if let Some(uid) = query.unit_id {
        if let Err(err) = ensure_unit_access(&state, &claims, uid).await {
            return err;
        }
    }
    let scoped_ids =
        if query.unit_id.is_none() && claims.role != "owner" {
            match accessible_unit_ids(&state, &claims).await {
                Ok(ids) => Some(ids),
                Err(err) => return err,
            }
        } else {
            None
        };

    // Ambil order rental & jasa yang belum selesai dari PostgreSQL (evaluasi overdue memakai jam DB)
    let rows = if let Some(uid) = query.unit_id {
        sqlx::query_as::<_, OrderDbRow>(
            "SELECT o.id, o.trx_id, o.unit_id, o.product_id, o.item_name, o.order_type,
                    o.customer_name, o.start_time, o.expected_end_time, o.actual_end_time,
                    o.duration, o.duration_unit, o.qty, o.status, o.assigned_staff,
                    o.deposit_amount, o.penalty_fee, o.notes,
                    (o.expected_end_time < now()) AS is_overdue
             FROM rental_service_orders o
             JOIN business_units u ON u.id = o.unit_id
             WHERE u.owner_id = $1 AND o.unit_id = $2
               AND o.status NOT IN ('returned', 'completed', 'cancelled')
             ORDER BY o.expected_end_time ASC",
        )
        .bind(owner_id as i32)
        .bind(uid as i32)
        .fetch_all(&state.db)
        .await
    } else if let Some(ids) = &scoped_ids {
        sqlx::query_as::<_, OrderDbRow>(
            "SELECT o.id, o.trx_id, o.unit_id, o.product_id, o.item_name, o.order_type,
                    o.customer_name, o.start_time, o.expected_end_time, o.actual_end_time,
                    o.duration, o.duration_unit, o.qty, o.status, o.assigned_staff,
                    o.deposit_amount, o.penalty_fee, o.notes,
                    (o.expected_end_time < now()) AS is_overdue
             FROM rental_service_orders o
             JOIN business_units u ON u.id = o.unit_id
             WHERE u.owner_id = $1 AND o.unit_id = ANY($2)
               AND o.status NOT IN ('returned', 'completed', 'cancelled')
             ORDER BY o.expected_end_time ASC",
        )
        .bind(owner_id as i32)
        .bind(ids)
        .fetch_all(&state.db)
        .await
    } else {
        sqlx::query_as::<_, OrderDbRow>(
            "SELECT o.id, o.trx_id, o.unit_id, o.product_id, o.item_name, o.order_type,
                    o.customer_name, o.start_time, o.expected_end_time, o.actual_end_time,
                    o.duration, o.duration_unit, o.qty, o.status, o.assigned_staff,
                    o.deposit_amount, o.penalty_fee, o.notes,
                    (o.expected_end_time < now()) AS is_overdue
             FROM rental_service_orders o
             JOIN business_units u ON u.id = o.unit_id
             WHERE u.owner_id = $1
               AND o.status NOT IN ('returned', 'completed', 'cancelled')
             ORDER BY o.expected_end_time ASC",
        )
        .bind(owner_id as i32)
        .fetch_all(&state.db)
        .await
    };

    use rust_decimal::prelude::ToPrimitive;
    let hasil: Vec<RentalServiceOrderModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| {
                let mut st = r.status;
                // Auto-flag jika sewa aktif telah melewati expected_end_time (konsisten dengan jam PostgreSQL)
                if r.order_type == "rental" && st == "active" && r.is_overdue {
                    st = "overdue".to_string();
                }

                    RentalServiceOrderModel {
                        id: r.id as i64,
                        trx_id: r.trx_id as i64,
                        unit_id: r.unit_id as i64,
                        product_id: r.product_id.map(|p| p as i64),
                        item_name: r.item_name,
                        order_type: r.order_type,
                        customer_name: r.customer_name,
                        start_time: r.start_time.format("%Y-%m-%d %H:%M").to_string(),
                        expected_end_time: r.expected_end_time.format("%Y-%m-%d %H:%M").to_string(),
                        actual_end_time: r
                            .actual_end_time
                            .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
                        duration: r.duration,
                        duration_unit: r.duration_unit,
                        qty: r.qty,
                        status: st,
                        assigned_staff: r.assigned_staff,
                        deposit_amount: r.deposit_amount.and_then(|d| d.to_f64()).unwrap_or(0.0),
                        penalty_fee: r.penalty_fee.and_then(|d| d.to_f64()).unwrap_or(0.0),
                        notes: r.notes,
                    }
                })
                .collect(),
        Err(e) => {
            tracing::error!("Gagal mengambil active rental/service orders: {}", e);
            Vec::new()
        }
    };

    Json(ApiResponse::<Vec<RentalServiceOrderModel>> {
        status: "success".to_string(),
        message: "Daftar pesanan sewa dan jasa berhasil diambil.".to_string(),
        data: Some(hasil),
    })
    .into_response()
}

// 8. PENGEMBALIAN BARANG SEWA (RETURN RENTAL)
pub async fn return_rental(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<ReturnRentalRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return err;
    }
    let owner_id = claims.owner_id;

    // Ambil order beserta status, unit, produk, dan qty untuk restore stok
    let order_info: Option<(i32, Option<i32>, String, String, Option<String>, i32)> =
        sqlx::query_as(
            "SELECT o.unit_id, o.product_id, o.item_name, o.status, o.customer_name, o.qty
         FROM rental_service_orders o
         JOIN business_units u ON u.id = o.unit_id
         WHERE o.id = $1 AND u.owner_id = $2 AND o.order_type = 'rental'",
        )
        .bind(payload.order_id as i32)
        .bind(owner_id as i32)
        .fetch_optional(&state.db)
        .await
        .unwrap_or(None);

    let Some((unit_id, product_id, item_name, status, cust, qty)) = order_info else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Pesanan sewa tidak ditemukan atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if let Err(err) = ensure_unit_access(&state, &claims, unit_id as i64).await {
        return err;
    }

    // Cegah pengembalian ganda / manipulasi status order yang sudah selesai
    if !["active", "overdue"].contains(&status.as_str()) {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: format!(
                    "Pesanan sewa #{} sudah berstatus '{}' dan tidak dapat dikembalikan lagi.",
                    payload.order_id, status
                ),
                data: None,
            }),
        )
            .into_response();
    }

    let penalty = payload.penalty_fee.unwrap_or(0.0);
    let penalty_dec = match parse_non_negative_decimal(penalty, "Denda") {
        Ok(d) => d,
        Err((status, msg)) => {
            return (
                status,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: msg,
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let qty_restore = qty.max(1);

    // Proses atomik: ubah status, pulihkan stok inventori, dan catat mutasi masuk.
    let mut tx = match state.db.begin().await {
        Ok(t) => t,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi return_rental: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memproses pengembalian sewa.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let updated = sqlx::query(
        "UPDATE rental_service_orders
         SET status = 'returned', actual_end_time = now(), penalty_fee = $1,
             notes = COALESCE(notes, '') || ' [Dikembalikan: ' || COALESCE($2, 'Sesuai kondisi') || ']'
         WHERE id = $3 AND status IN ('active', 'overdue')",
    )
    .bind(penalty_dec)
    .bind(payload.notes.clone())
    .bind(payload.order_id as i32)
    .execute(&mut *tx)
    .await;

    match updated {
        Ok(r) if r.rows_affected() > 0 => {}
        Ok(_) => {
            let _ = tx.rollback().await;
            return (
                StatusCode::CONFLICT,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Pesanan sewa sudah diproses oleh transaksi lain.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        Err(e) => {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal memperbarui status sewa #{}: {}", payload.order_id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui status sewa.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    // Pulihkan stok hanya untuk aset rental yang terhubung ke produk inventori.
    if let Some(pid) = product_id {
        let inv_row: Result<Option<(i32,)>, sqlx::Error> = sqlx::query_as(
            "UPDATE inventories SET qty = qty + $1
             WHERE unit_id = $2 AND product_id = $3
             RETURNING id",
        )
        .bind(qty_restore)
        .bind(unit_id)
        .bind(pid)
        .fetch_optional(&mut *tx)
        .await;

        match inv_row {
            Ok(Some((inv_id,))) => {
                let _ = sqlx::query(
                    "INSERT INTO stock_movements (inventory_id, tipe, qty, tanggal, unit_tujuan_id, created_at)
                     VALUES ($1, 'masuk', $2, now(), $3, now())",
                )
                .bind(inv_id)
                .bind(qty_restore)
                .bind(unit_id)
                .execute(&mut *tx)
                .await;
            }
            Ok(None) => {
                tracing::warn!(
                    "Inventori untuk produk #{} di unit #{} tidak ditemukan saat restore stok rental.",
                    pid,
                    unit_id
                );
            }
            Err(e) => {
                let _ = tx.rollback().await;
                state.metrics.inc_db_error();
                tracing::error!("Gagal memulihkan stok rental order #{}: {}", payload.order_id, e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<()> {
                        status: "error".to_string(),
                        message: "Gagal memulihkan stok inventori.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
    }

    // Catat ke audit trail (dalam transaksi yang sama)
    let _ = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, 'kasir', 'Pengembalian Sewa', 'Kasir', $3, $4, now())",
    )
    .bind(owner_id as i32)
    .bind(&claims.sub)
    .bind(format!("Order Sewa #{}", payload.order_id))
    .bind(format!(
        "Barang \"{}\" telah dikembalikan oleh {}. Qty: {}. Denda keterlambatan/kerusakan: Rp {:.0}",
        item_name,
        cust.unwrap_or_else(|| "Pelanggan".to_string()),
        qty_restore,
        penalty
    ))
    .execute(&mut *tx)
    .await;

    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit pengembalian sewa #{}: {}", payload.order_id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Gagal menyimpan pengembalian sewa.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        Json(ApiResponse::<()> {
            status: "success".to_string(),
            message: format!(
                "Barang sewa \"{}\" berhasil dikembalikan ke inventori! (Denda: Rp {:.0})",
                item_name, penalty
            ),
            data: None,
        }),
    )
        .into_response()
}

// 9. UPDATE STATUS JASA / LAYANAN / SERVIS (BERIKUT PENUGASAN PETUGAS/TEKNISI)
pub async fn update_service_status(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<UpdateServiceStatusRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager", "kasir"]) {
        return err;
    }
    let owner_id = claims.owner_id;

    let order_row: Option<(i64, String)> = sqlx::query_as(
        "SELECT o.unit_id::bigint, o.status
         FROM rental_service_orders o
         JOIN business_units u ON u.id = o.unit_id
         WHERE o.id = $1 AND u.owner_id = $2 AND o.order_type = 'service'",
    )
    .bind(payload.order_id)
    .bind(owner_id)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);
    let Some((order_unit, current_status)) = order_row else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Order layanan jasa tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };
    if let Err(err) = ensure_unit_access(&state, &claims, order_unit).await {
        return err;
    }

    if matches!(current_status.as_str(), "completed" | "cancelled") {
        return (
            StatusCode::CONFLICT,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: format!(
                    "Status layanan jasa sudah '{}' dan tidak dapat diubah lagi.",
                    current_status
                ),
                data: None,
            }),
        )
            .into_response();
    }

    let valid_status = ["queued", "in_progress", "ready", "completed", "cancelled"];
    if !valid_status.contains(&payload.status.as_str()) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message:
                    "Status layanan tidak valid. Pilihan: queued, in_progress, ready, completed"
                        .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let is_done = payload.status == "completed" || payload.status == "cancelled";

    let res = sqlx::query(
        "UPDATE rental_service_orders
         SET status = $1,
             assigned_staff = COALESCE($2, assigned_staff),
             actual_end_time = CASE WHEN $3 THEN now() ELSE actual_end_time END,
             notes = CASE WHEN $4 IS NOT NULL THEN COALESCE(notes, '') || ' [' || $4 || ']' ELSE notes END
         WHERE id = $5 AND unit_id IN (SELECT id FROM business_units WHERE owner_id = $6)
           AND order_type = 'service'",
    )
    .bind(&payload.status)
    .bind(payload.assigned_staff)
    .bind(is_done)
    .bind(payload.notes)
    .bind(payload.order_id as i32)
    .bind(owner_id as i32)
    .execute(&state.db)
    .await;

    match res {
        Ok(r) if r.rows_affected() > 0 => (
            StatusCode::OK,
            Json(ApiResponse::<()> {
                status: "success".to_string(),
                message: format!(
                    "Status tugas layanan jasa berhasil diubah menjadi: {}",
                    payload.status.to_uppercase()
                ),
                data: None,
            }),
        )
            .into_response(),
        Ok(_) => (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Order layanan jasa tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response(),
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal update status layanan #{}: {}", payload.order_id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui status layanan.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

#[cfg(test)]
mod refund_tests {
    use super::{distribusi_void, hitung_nilai_refund, refund_masih_boleh};
    use rust_decimal::Decimal;
    use std::str::FromStr;

    fn dec(value: &str) -> Decimal {
        Decimal::from_str(value).expect("decimal valid")
    }

    #[test]
    fn full_refund_matches_line_value() {
        assert_eq!(
            hitung_nilai_refund(dec("100000"), 2, 2, Decimal::ONE),
            dec("100000.00")
        );
        assert_eq!(
            hitung_nilai_refund(dec("100000"), 2, 2, dec("0.9")),
            dec("90000.00")
        );
    }

    #[test]
    fn partial_refund_is_rounded_to_two_decimals() {
        assert_eq!(
            hitung_nilai_refund(dec("10000"), 3, 1, Decimal::ONE),
            dec("3333.33")
        );
        assert_eq!(
            hitung_nilai_refund(dec("50000"), 2, 1, Decimal::ONE),
            dec("25000.00")
        );
    }

    #[test]
    fn invalid_or_zero_refund_returns_zero() {
        assert_eq!(
            hitung_nilai_refund(dec("10000"), 0, 1, Decimal::ONE),
            Decimal::ZERO
        );
        assert_eq!(
            hitung_nilai_refund(dec("10000"), 2, 0, Decimal::ONE),
            Decimal::ZERO
        );
        assert_eq!(
            hitung_nilai_refund(Decimal::ZERO, 2, 1, Decimal::ONE),
            Decimal::ZERO
        );
    }

    #[test]
    fn cumulative_refund_cannot_exceed_transaction_total() {
        assert!(refund_masih_boleh(dec("100"), dec("40"), dec("60")));
        assert!(!refund_masih_boleh(dec("100"), dec("40"), dec("60.01")));
        assert!(!refund_masih_boleh(dec("100"), dec("100"), dec("1")));
        assert!(!refund_masih_boleh(dec("100"), dec("0"), Decimal::ZERO));
    }

    #[test]
    fn void_distribution_makes_items_sum_to_header() {
        let hasil = distribusi_void(vec![dec("30000.00"), dec("60000.00")], dec("90000.01"));
        assert_eq!(hasil.iter().sum::<Decimal>(), dec("90000.01"));
        assert_eq!(hasil[0], dec("30000.00"));
        assert_eq!(hasil[1], dec("60000.01"));

        let sama = distribusi_void(vec![dec("10.00"), dec("20.00")], dec("30.00"));
        assert_eq!(sama, vec![dec("10.00"), dec("20.00")]);

        assert!(distribusi_void(Vec::new(), dec("5")).is_empty());
    }

    #[test]
    fn parse_non_negative_decimal_rejects_overflow_and_non_finite() {
        use super::parse_non_negative_decimal;
        assert!(parse_non_negative_decimal(1e30, "Harga").is_err());
        assert!(parse_non_negative_decimal(1e12, "Harga").is_err());
        assert!(parse_non_negative_decimal(-1.0, "Harga").is_err());
        assert!(parse_non_negative_decimal(f64::NAN, "Harga").is_err());
        assert!(parse_non_negative_decimal(f64::INFINITY, "Harga").is_err());
        assert_eq!(
            parse_non_negative_decimal(25_000.5, "Harga").unwrap(),
            dec("25000.50")
        );
    }

    #[test]
    fn cashier_discount_limit_enforced_only_for_kasir() {
        use super::check_cashier_discount_limit;
        // Kasir diskon 20% dari 100.000 = 20.000 -> diizinkan
        assert!(check_cashier_discount_limit("kasir", 20.0, dec("100000"), dec("20000")).is_ok());
        // Kasir diskon 20.01% -> ditolak 403
        assert!(check_cashier_discount_limit("kasir", 20.0, dec("100000"), dec("20001")).is_err());
        // Owner & Manager bebas memberikan diskon lebih besar
        assert!(check_cashier_discount_limit("owner", 20.0, dec("100000"), dec("90000")).is_ok());
        assert!(check_cashier_discount_limit("manager", 20.0, dec("100000"), dec("50000")).is_ok());
    }
}
