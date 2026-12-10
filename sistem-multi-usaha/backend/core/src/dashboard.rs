use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use crate::auth::{accessible_unit_ids, ensure_unit_access};
use crate::models::{Claims, PaketLangganan};
use crate::schemas::ApiResponse;
use crate::state::AppState;

#[derive(Debug, Serialize)]
pub struct UnitPerformaItem {
    pub id: i64,
    pub nama: String,
    pub jenis_usaha: String,
    pub kategori_portofolio: String,
    pub pendapatan: f64,
    pub pengeluaran: f64,
    pub laba_bersih: f64,
    pub margin_persen: f64,
}

#[derive(Debug, Serialize)]
pub struct KonsolidasiDashboardResponse {
    pub total_unit_usaha: usize,
    pub total_pendapatan: f64,
    pub total_pengeluaran: f64,
    pub laba_bersih_konsolidasi: f64,
    pub margin_konsolidasi_persen: f64,
    pub total_produk_kritis: usize,
    pub sisa_kuota_ai: i32,
    pub paket_langganan: PaketLangganan,
    pub unit_performa: Vec<UnitPerformaItem>,
}

#[derive(Debug, Deserialize)]
pub struct LaporanQuery {
    pub unit_id: Option<i64>,
    pub tanggal_mulai: Option<chrono::NaiveDate>,
    pub tanggal_akhir: Option<chrono::NaiveDate>,
    pub metode_pembayaran: Option<String>,
    pub status_transaksi: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KategoriSummary {
    pub kategori: String,
    pub total: f64,
}

#[derive(Debug, Serialize)]
pub struct PerformaUnitSummary {
    pub unit_id: i64,
    pub nama_unit: String,
    pub pemasukan: f64,
    pub pengeluaran: f64,
    pub laba_bersih: f64,
    pub kontribusi_persen: f64,
}

#[derive(Debug, Serialize)]
pub struct LaporanKeuanganResponse {
    pub total_pemasukan: f64,
    pub total_pengeluaran: f64,
    pub arus_kas_bersih: f64,
    pub omzet_kotor: f64,
    pub diskon: f64,
    pub refund: f64,
    pub omzet_bersih: f64,
    pub hpp: f64,
    pub laba_kotor: f64,
    pub rincian_pemasukan_per_kategori: Vec<KategoriSummary>,
    pub rincian_pengeluaran_per_kategori: Vec<KategoriSummary>,
    pub performa_unit: Vec<PerformaUnitSummary>,
}

// 1. RINGKASAN DASHBOARD OWNER KONSOLIDASI (Strict Auth & Real-Time dari PostgreSQL)
pub async fn get_dashboard_summary(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;
    let is_owner = claims.role == "owner";

    // Ambil data paket & kuota dari tabel PostgreSQL `users`
    let user_row = sqlx::query_as::<_, (Option<String>, Option<i32>)>(
        "SELECT tier, sisa_kuota_ai FROM users WHERE id = $1",
    )
    .bind(owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let (tier_str, sisa_ai) = user_row.unwrap_or((Some("pro".to_string()), Some(250)));
    let paket = match tier_str.as_deref() {
        Some("enterprise") => PaketLangganan::Enterprise,
        Some("free") => PaketLangganan::Free,
        _ => PaketLangganan::Pro,
    };

    // Agregasi tunggal (CTE) untuk menghindari N+1 query per unit usaha
    let agg_rows = sqlx::query_as::<
        _,
        (
            i32,
            String,
            String,
            Option<String>,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
        ),
    >(
        "WITH scoped_units AS (
             SELECT u.id, u.nama, u.jenis_usaha, u.kategori_portofolio
             FROM business_units u
             WHERE u.owner_id = $1
               AND ($2 OR EXISTS(SELECT 1 FROM user_units uu WHERE uu.unit_id = u.id AND uu.user_id = $3))
         ),
         pos_agg AS (
             SELECT t.unit_id, COALESCE(SUM(t.total), 0) AS pendapatan_pos
             FROM transactions t
             JOIN scoped_units su ON su.id = t.unit_id
             WHERE t.status = 'selesai'
             GROUP BY t.unit_id
         ),
         ref_agg AS (
             SELECT t.unit_id, COALESCE(SUM(r.jumlah), 0) AS total_refund
             FROM transaction_refunds r
             JOIN transactions t ON t.id = r.transaction_id
             JOIN scoped_units su ON su.id = t.unit_id
             GROUP BY t.unit_id
         ),
         cf_agg AS (
             SELECT c.unit_id,
                    COALESCE(SUM(CASE WHEN c.jenis = 'masuk' THEN c.jumlah ELSE 0 END), 0) AS cash_masuk,
                    COALESCE(SUM(CASE WHEN c.jenis = 'keluar' THEN c.jumlah ELSE 0 END), 0) AS cash_keluar
             FROM cash_flows c
             JOIN scoped_units su ON su.id = c.unit_id
             GROUP BY c.unit_id
         )
         SELECT su.id,
                su.nama,
                su.jenis_usaha,
                su.kategori_portofolio,
                COALESCE(p.pendapatan_pos, 0),
                COALESCE(r.total_refund, 0),
                COALESCE(cf.cash_masuk, 0),
                COALESCE(cf.cash_keluar, 0)
         FROM scoped_units su
         LEFT JOIN pos_agg p ON p.unit_id = su.id
         LEFT JOIN ref_agg r ON r.unit_id = su.id
         LEFT JOIN cf_agg cf ON cf.unit_id = su.id
         ORDER BY su.id ASC",
    )
    .bind(owner_id as i32)
    .bind(is_owner)
    .bind(claims.user_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let total_unit = agg_rows.len();
    let mut unit_performa: Vec<UnitPerformaItem> = Vec::with_capacity(total_unit);
    let mut total_pendapatan = 0.0;
    let mut total_pengeluaran = 0.0;

    for (uid, nama, jenis_usaha, kat_opt, pos_dec, ref_dec, masuk_dec, keluar_dec) in agg_rows {
        let pendapatan_pos = pos_dec.to_f64().unwrap_or(0.0);
        let refund = ref_dec.to_f64().unwrap_or(0.0);
        let cash_masuk = masuk_dec.to_f64().unwrap_or(0.0);
        let pengeluaran = keluar_dec.to_f64().unwrap_or(0.0);

        let pendapatan = (pendapatan_pos - refund) + cash_masuk;
        let laba = pendapatan - pengeluaran;
        let margin = if pendapatan > 0.0 {
            (laba / pendapatan) * 100.0
        } else {
            0.0
        };

        total_pendapatan += pendapatan;
        total_pengeluaran += pengeluaran;

        unit_performa.push(UnitPerformaItem {
            id: uid as i64,
            nama,
            jenis_usaha,
            kategori_portofolio: kat_opt.unwrap_or_else(|| "Star".to_string()),
            pendapatan,
            pengeluaran,
            laba_bersih: laba,
            margin_persen: (margin * 10.0).round() / 10.0,
        });
    }

    let laba_bersih = total_pendapatan - total_pengeluaran;
    let margin_persen = if total_pendapatan > 0.0 {
        (laba_bersih / total_pendapatan) * 100.0
    } else {
        0.0
    };

    // Hitung produk kritis dari view PostgreSQL (disesuaikan peran & mengecualikan jasa)
    let total_produk_kritis: i64 = sqlx::query_scalar(
        "SELECT COUNT(*)
         FROM view_produk_stok_kritis v
         JOIN business_units b ON b.id = v.unit_id
         JOIN products p ON p.id = v.product_id
         WHERE b.owner_id = $1
           AND ($2 OR EXISTS(SELECT 1 FROM user_units uu WHERE uu.unit_id = b.id AND uu.user_id = $3))
           AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'",
    )
    .bind(owner_id as i32)
    .bind(is_owner)
    .bind(claims.user_id as i32)
    .fetch_one(&state.db)
    .await
    .unwrap_or(0);

    let res = KonsolidasiDashboardResponse {
        total_unit_usaha: total_unit,
        total_pendapatan,
        total_pengeluaran,
        laba_bersih_konsolidasi: laba_bersih,
        margin_konsolidasi_persen: (margin_persen * 10.0).round() / 10.0,
        total_produk_kritis: total_produk_kritis as usize,
        sisa_kuota_ai: sisa_ai.unwrap_or(250),
        paket_langganan: paket,
        unit_performa,
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<KonsolidasiDashboardResponse> {
            status: "success".to_string(),
            message: "Ringkasan konsolidasi multi-usaha berhasil dihitung dari PostgreSQL."
                .to_string(),
            data: Some(res),
        }),
    )
        .into_response()
}

// 2. LAPORAN KEUANGAN & ARUS KAS (Strict Auth dari PostgreSQL)
pub async fn get_laporan_keuangan(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Query(query): Query<LaporanQuery>,
) -> impl IntoResponse {
    let owner_id = claims.owner_id;

    if let Some(uid) = query.unit_id {
        if let Err(err) = ensure_unit_access(&state, &claims, uid).await {
            return err;
        }
    }
    if query
        .tanggal_mulai
        .zip(query.tanggal_akhir)
        .is_some_and(|(start, end)| start > end)
    {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<LaporanKeuanganResponse> {
                status: "error".to_string(),
                message: "Tanggal mulai tidak boleh setelah tanggal akhir.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let scoped_ids = if query.unit_id.is_none() && claims.role != "owner" {
            match accessible_unit_ids(&state, &claims).await {
                Ok(ids) => Some(ids),
                Err(error) => return error,
            }
        } else {
            None
        };
    let selected_status = query.status_transaksi.as_deref().or(Some("selesai"));
    let rows = sqlx::query_as::<
        _,
        (
            i32,
            String,
            rust_decimal::Decimal,
            String,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
        ),
    >(
        "SELECT t.unit_id, u.nama, t.total, t.metode_bayar,
                COALESCE((SELECT SUM(ti.harga_satuan * ti.qty)
                          FROM transaction_items ti WHERE ti.trx_id = t.id), t.total),
                COALESCE((SELECT SUM(COALESCE(NULLIF(ti.harga_beli_saat_transaksi, 0), p.harga_beli, 0) * ti.qty)
                          FROM transaction_items ti
                          LEFT JOIN products p ON p.id = ti.product_id
                          WHERE ti.trx_id = t.id AND ti.item_type = 'barang'), 0)
         FROM transactions t
         JOIN business_units u ON u.id = t.unit_id
         WHERE u.owner_id = $1
           AND ($2::INT IS NULL OR t.unit_id = $2)
           AND ($3::DATE IS NULL OR t.tanggal >= $3::DATE)
           AND ($4::DATE IS NULL OR t.tanggal < ($4::DATE + INTERVAL '1 day'))
           AND ($5::TEXT IS NULL OR t.metode_bayar = $5)
           AND ($6::TEXT IS NULL OR t.status = $6)
           AND ($7::INT[] IS NULL OR t.unit_id = ANY($7))
         ORDER BY t.tanggal, t.id",
    )
    .bind(owner_id as i32)
    .bind(query.unit_id.map(|unit_id| unit_id as i32))
    .bind(query.tanggal_mulai)
    .bind(query.tanggal_akhir)
    .bind(query.metode_pembayaran.as_deref())
    .bind(selected_status)
    .bind(scoped_ids.as_deref())
    .fetch_all(&state.db)
    .await;
    let rows = match rows {
        Ok(rows) => rows,
        Err(error) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengambil transaksi laporan: {}", error);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<LaporanKeuanganResponse> {
                    status: "error".to_string(),
                    message: "Gagal memuat transaksi laporan keuangan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let cash_rows = sqlx::query_as::<_, (i32, String, String, String, rust_decimal::Decimal)>(
        "SELECT c.unit_id, u.nama, c.jenis, c.kategori, c.jumlah
         FROM cash_flows c
         JOIN business_units u ON u.id = c.unit_id
         WHERE u.owner_id = $1
           AND ($2::INT IS NULL OR c.unit_id = $2)
           AND ($3::DATE IS NULL OR c.tanggal >= $3::DATE)
           AND ($4::DATE IS NULL OR c.tanggal <= $4::DATE)
           AND ($5::INT[] IS NULL OR c.unit_id = ANY($5))
           AND c.kategori <> 'Penjualan POS'",
    )
    .bind(owner_id as i32)
    .bind(query.unit_id.map(|unit_id| unit_id as i32))
    .bind(query.tanggal_mulai)
    .bind(query.tanggal_akhir)
    .bind(scoped_ids.as_deref())
    .fetch_all(&state.db)
    .await;
    let cash_rows = match cash_rows {
        Ok(rows) => rows,
        Err(error) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengambil arus kas laporan: {}", error);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<LaporanKeuanganResponse> {
                    status: "error".to_string(),
                    message: "Gagal memuat data arus kas laporan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };
    let refund_rows = sqlx::query_as::<_, (rust_decimal::Decimal, rust_decimal::Decimal)>(
        "SELECT
            COALESCE((SELECT SUM(r.jumlah)
                      FROM transaction_refunds r
                      JOIN transactions t ON t.id = r.transaction_id
                      JOIN business_units u ON u.id = t.unit_id
                      WHERE u.owner_id = $1
                        AND ($2::INT IS NULL OR t.unit_id = $2)
                        AND ($3::DATE IS NULL OR r.created_at >= $3::DATE)
                        AND ($4::DATE IS NULL OR r.created_at < ($4::DATE + INTERVAL '1 day'))
                        AND ($5::TEXT IS NULL OR t.metode_bayar = $5)
                        AND ($6::TEXT IS NULL OR t.status = $6)
                        AND ($7::INT[] IS NULL OR t.unit_id = ANY($7))), 0),
            COALESCE((SELECT SUM(ri.harga_beli_saat_refund * ri.qty)
                      FROM transaction_refund_items ri
                      JOIN transaction_refunds r ON r.id = ri.refund_id
                      JOIN transactions t ON t.id = r.transaction_id
                      JOIN business_units u ON u.id = t.unit_id
                      LEFT JOIN products p ON p.id = ri.product_id
                      WHERE u.owner_id = $1
                        AND ($2::INT IS NULL OR t.unit_id = $2)
                        AND ($3::DATE IS NULL OR r.created_at >= $3::DATE)
                        AND ($4::DATE IS NULL OR r.created_at < ($4::DATE + INTERVAL '1 day'))
                        AND ($5::TEXT IS NULL OR t.metode_bayar = $5)
                        AND ($6::TEXT IS NULL OR t.status = $6)
                        AND ($7::INT[] IS NULL OR t.unit_id = ANY($7))
                        AND ri.item_type = 'barang'), 0)",
    )
    .bind(owner_id as i32)
    .bind(query.unit_id.map(|unit_id| unit_id as i32))
    .bind(query.tanggal_mulai)
    .bind(query.tanggal_akhir)
    .bind(query.metode_pembayaran.as_deref())
    .bind(selected_status)
    .bind(scoped_ids.as_deref())
    .fetch_one(&state.db)
    .await;
    let (refund_total, refund_hpp) = match refund_rows {
        Ok((refund, refund_hpp)) => (
            refund.to_f64().unwrap_or_default(),
            refund_hpp.to_f64().unwrap_or_default(),
        ),
        Err(error) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal mengambil data refund laporan: {}", error);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<LaporanKeuanganResponse> {
                    status: "error".to_string(),
                    message: "Gagal memuat data refund laporan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let refund_unit_rows: Vec<(i32, String, rust_decimal::Decimal)> = sqlx::query_as(
        "SELECT t.unit_id, u.nama, COALESCE(SUM(r.jumlah), 0)
         FROM transaction_refunds r
         JOIN transactions t ON t.id = r.transaction_id
         JOIN business_units u ON u.id = t.unit_id
         WHERE u.owner_id = $1
           AND ($2::INT IS NULL OR t.unit_id = $2)
           AND ($3::DATE IS NULL OR r.created_at >= $3::DATE)
           AND ($4::DATE IS NULL OR r.created_at < ($4::DATE + INTERVAL '1 day'))
           AND ($5::TEXT IS NULL OR t.metode_bayar = $5)
           AND ($6::TEXT IS NULL OR t.status = $6)
           AND ($7::INT[] IS NULL OR t.unit_id = ANY($7))
         GROUP BY t.unit_id, u.nama",
    )
    .bind(owner_id as i32)
    .bind(query.unit_id.map(|unit_id| unit_id as i32))
    .bind(query.tanggal_mulai)
    .bind(query.tanggal_akhir)
    .bind(query.metode_pembayaran.as_deref())
    .bind(selected_status)
    .bind(scoped_ids.as_deref())
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let mut total_pengeluaran = 0.0;
    use std::collections::{BTreeMap, HashMap};
    let mut map_pemasukan: HashMap<String, f64> = HashMap::new();
    let mut map_pengeluaran: HashMap<String, f64> = HashMap::new();
    // unit_id -> (nama_unit, pemasukan, pengeluaran)
    let mut map_unit: BTreeMap<i64, (String, f64, f64)> = BTreeMap::new();
    let mut omzet_kotor = 0.0;
    let mut omzet_bersih = 0.0;
    let mut hpp = 0.0;

    for (unit_id, nama_unit, total_dec, metode, gross_dec, hpp_dec) in rows {
        let jml = total_dec.to_f64().unwrap_or_default();
        omzet_bersih += jml;
        omzet_kotor += gross_dec.to_f64().unwrap_or_default();
        hpp += hpp_dec.to_f64().unwrap_or_default();
        *map_pemasukan
            .entry(format!("Penjualan ({})", metode))
            .or_insert(0.0) += jml;
        let entry = map_unit
            .entry(unit_id as i64)
            .or_insert_with(|| (nama_unit, 0.0, 0.0));
        entry.1 += jml;
    }
    for (unit_id, nama_unit, refund_dec) in refund_unit_rows {
        let ref_val = refund_dec.to_f64().unwrap_or_default();
        let entry = map_unit
            .entry(unit_id as i64)
            .or_insert_with(|| (nama_unit, 0.0, 0.0));
        entry.1 = (entry.1 - ref_val).max(0.0);
    }
    let penjualan_sebelum_refund = omzet_bersih;
    let diskon = (omzet_kotor - penjualan_sebelum_refund).max(0.0);
    let omzet_bersih = (penjualan_sebelum_refund - refund_total).max(0.0);
    let hpp = (hpp - refund_hpp).max(0.0);
    let mut total_pemasukan = omzet_bersih;
    if refund_total > 0.0 {
        map_pemasukan.insert("Refund Penjualan".to_string(), -refund_total);
    }

    for (unit_id, nama_unit, jenis, kategori, jumlah) in cash_rows {
        let jml = jumlah.to_f64().unwrap_or(0.0);
        let entry = map_unit
            .entry(unit_id as i64)
            .or_insert_with(|| (nama_unit, 0.0, 0.0));
        if jenis.eq_ignore_ascii_case("masuk") {
            total_pemasukan += jml;
            *map_pemasukan.entry(kategori).or_insert(0.0) += jml;
            entry.1 += jml;
        } else {
            total_pengeluaran += jml;
            *map_pengeluaran.entry(kategori).or_insert(0.0) += jml;
            entry.2 += jml;
        }
    }

    let rincian_pemasukan_per_kategori: Vec<KategoriSummary> = map_pemasukan
        .into_iter()
        .map(|(kategori, total)| KategoriSummary { kategori, total })
        .collect();
    let rincian_pengeluaran_per_kategori: Vec<KategoriSummary> = map_pengeluaran
        .into_iter()
        .map(|(kategori, total)| KategoriSummary { kategori, total })
        .collect();

    let total_unit_pemasukan: f64 = map_unit.values().map(|(_, p, _)| p.max(0.0)).sum();
    let mut performa_unit: Vec<PerformaUnitSummary> = map_unit
        .into_iter()
        .map(|(unit_id, (nama_unit, pemasukan, pengeluaran))| {
            let kontribusi_persen = if total_unit_pemasukan > 0.0 {
                ((pemasukan.max(0.0) / total_unit_pemasukan) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            PerformaUnitSummary {
                unit_id,
                nama_unit,
                pemasukan,
                pengeluaran,
                laba_bersih: pemasukan - pengeluaran,
                kontribusi_persen,
            }
        })
        .collect();
    performa_unit.sort_by(|a, b| b.pemasukan.total_cmp(&a.pemasukan));

    let res = LaporanKeuanganResponse {
        total_pemasukan,
        total_pengeluaran,
        arus_kas_bersih: total_pemasukan - total_pengeluaran,
        omzet_kotor,
        diskon,
        refund: refund_total,
        omzet_bersih,
        hpp,
        laba_kotor: omzet_bersih - hpp,
        rincian_pemasukan_per_kategori,
        rincian_pengeluaran_per_kategori,
        performa_unit,
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<LaporanKeuanganResponse> {
            status: "success".to_string(),
            message: "Laporan keuangan berhasil dihitung dari PostgreSQL.".to_string(),
            data: Some(res),
        }),
    )
        .into_response()
}
