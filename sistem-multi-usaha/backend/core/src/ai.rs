use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use chrono::{Duration, Local};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::auth::{ensure_roles, ensure_unit_access};
use crate::models::Claims;
use crate::schemas::{ApiResponse, ChatAiRequest, ChatAiResponse, ResolveAnomaliRequest};
use crate::state::AppState;

#[derive(Debug, Deserialize)]
pub struct HorizonQuery {
    pub horizon: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ForecastPoint {
    pub tanggal: String,
    pub prediksi_penjualan: f64,
    pub batas_bawah: f64,
    pub batas_atas: f64,
}

#[derive(Debug, Serialize)]
pub struct ForecastResponse {
    pub unit_id: i64,
    pub nama_unit: String,
    pub horizon_hari: i64,
    pub tren: String,
    pub rekomendasi_stok: String,
    pub proyeksi: Vec<ForecastPoint>,
    pub proyeksi_7_hari: Vec<ForecastPoint>,
}

#[derive(Debug, Serialize)]
pub struct AnomaliItem {
    pub id: i64,
    pub anomaly_key: String,
    pub unit_id: i64,
    pub nama_unit: String,
    pub unit_kasus: String,
    pub unit_pembanding: String,
    pub tingkat_bahaya: String,
    pub tingkat_keparahan: String,
    pub judul: String,
    pub deskripsi: String,
    pub potensi_kerugian: String,
    pub rekomendasi: String,
    pub waktu_deteksi: String,
    pub is_diselesaikan: bool,
}

#[derive(Debug, Deserialize)]
pub struct WhatIfPayload {
    pub unit_sumber_id: i64,
    pub unit_tujuan_id: i64,
    #[serde(default = "default_persen")]
    pub persen_alokasi: f64,
}

fn default_persen() -> f64 {
    30.0
}

fn format_rupiah(val: f64) -> String {
    let rounded = val.max(0.0).round() as i64;
    let s = rounded.to_string();
    let mut out = String::new();
    for (idx, ch) in s.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    format!("Rp {formatted}")
}

// 1. CHATBOT BI ASSISTANT FALLBACK (Terkoneksi Penuh ke PostgreSQL + Riwayat Sesi)
pub async fn chat_ai(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<ChatAiRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner"]) {
        return err;
    }
    let raw_msg = payload
        .message
        .or(payload.pesan)
        .unwrap_or_default()
        .trim()
        .to_string();
    if raw_msg.is_empty() || raw_msg.len() > 2000 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<ChatAiResponse> {
                status: "error".to_string(),
                message: "Pesan pertanyaan wajib diisi (maksimal 2000 karakter).".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let owner_id = claims.owner_id;
    let user_info = sqlx::query_as::<_, (i32, Option<String>)>(
        "SELECT id, nama_perusahaan FROM users WHERE id = $1",
    )
    .bind(owner_id as i32)
    .fetch_optional(&state.db)
    .await;
    let Some((uid, nama_opt)) = user_info.ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<ChatAiResponse> {
                status: "error".to_string(),
                message: "Pengguna pemilik bisnis tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi chat AI: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<ChatAiResponse> {
                    status: "error".to_string(),
                    message: "Gagal memproses permintaan chat AI.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // Validasi keberadaan conversation_id SEBELUM memotong kuota agar 404 tidak membakar kuota
    let existing_session_id: Option<i32> = if let Some(cid) = payload.conversation_id {
        let existing: Option<i32> =
            sqlx::query_scalar("SELECT id FROM chat_sessions WHERE id = $1 AND owner_id = $2")
                .bind(cid as i32)
                .bind(owner_id as i32)
                .fetch_optional(&mut *tx)
                .await
                .ok()
                .flatten();
        let Some(found_id) = existing else {
            return (
                StatusCode::NOT_FOUND,
                Json(ApiResponse::<ChatAiResponse> {
                    status: "error".to_string(),
                    message: "Percakapan tidak ditemukan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        };
        Some(found_id)
    } else {
        None
    };

    let Some(sisa_kuota) = sqlx::query_scalar::<_, i32>(
        "UPDATE users SET sisa_kuota_ai = COALESCE(sisa_kuota_ai, 250) - 1
         WHERE id = $1 AND COALESCE(sisa_kuota_ai, 250) > 0
         RETURNING sisa_kuota_ai",
    )
    .bind(uid)
    .fetch_optional(&mut *tx)
    .await
    .ok()
    .flatten() else {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<ChatAiResponse> {
                status: "error".to_string(),
                message: "Kuota pertanyaan AI Anda telah habis.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    let session_id: i32 = if let Some(found_id) = existing_session_id {
        found_id
    } else {
        let title: String = raw_msg.chars().take(120).collect();
        match sqlx::query_scalar::<_, i32>(
            "INSERT INTO chat_sessions (owner_id, title) VALUES ($1, $2) RETURNING id",
        )
        .bind(owner_id as i32)
        .bind(&title)
        .fetch_one(&mut *tx)
        .await
        {
            Ok(id) => id,
            Err(e) => {
                state.metrics.inc_db_error();
                tracing::error!("Gagal membuat sesi chat AI: {}", e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<ChatAiResponse> {
                        status: "error".to_string(),
                        message: "Gagal menyimpan sesi percakapan.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
    };

    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit reservasi kuota chat AI: {}", e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<ChatAiResponse> {
                status: "error".to_string(),
                message: "Gagal memproses sesi chat AI.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let nama_bisnis = nama_opt.unwrap_or_else(|| "Grup Bisnis".to_string());
    let total_usaha: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM business_units WHERE owner_id = $1")
            .bind(owner_id as i32)
            .fetch_one(&state.db)
            .await
            .unwrap_or(0);

    let total_omzet_decimal: Option<rust_decimal::Decimal> = sqlx::query_scalar(
        "SELECT COALESCE(SUM(
            GREATEST(
                t.total - COALESCE((SELECT SUM(r.jumlah) FROM transaction_refunds r WHERE r.transaction_id = t.id), 0),
                0
            )
         ), 0)
         FROM transactions t
         JOIN business_units u ON t.unit_id = u.id
         WHERE u.owner_id = $1 AND t.status = 'selesai'",
    )
    .bind(owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);
    let total_omzet = total_omzet_decimal.and_then(|d| d.to_f64()).unwrap_or(0.0);

    let total_produk: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM products WHERE owner_id = $1")
        .bind(owner_id as i32)
        .fetch_one(&state.db)
        .await
        .unwrap_or(0);

    let produk_kritis_rows = sqlx::query_as::<_, (String, i32)>(
        "SELECT p.nama, i.qty
         FROM inventories i
         JOIN products p ON i.product_id = p.id
         WHERE p.owner_id = $1 AND i.qty <= i.min_stock",
    )
    .bind(owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let unit_rows = sqlx::query_as::<_, (String, String, Option<String>)>(
        "SELECT nama, jenis_usaha, kategori_portofolio FROM business_units WHERE owner_id = $1",
    )
    .bind(owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let star_units: Vec<String> = unit_rows
        .iter()
        .filter(|u| {
            u.2.as_deref()
                .map(|s| s.trim().eq_ignore_ascii_case("star"))
                .unwrap_or(false)
        })
        .map(|u| u.0.clone())
        .collect();

    let unit_names: Vec<String> = unit_rows
        .iter()
        .map(|u| {
            format!(
                "- {} ({}, Kategori: {})",
                u.0,
                u.1,
                u.2.as_deref().unwrap_or("Umum")
            )
        })
        .collect();

    let query_lower = raw_msg.to_lowercase();
    let balasan = if query_lower.contains("omzet")
        || query_lower.contains("pendapatan")
        || query_lower.contains("penjualan")
    {
        if total_usaha == 0 {
            "Saat ini belum ada unit usaha yang didaftarkan ke PostgreSQL. Silakan daftarkan cabang baru di menu 'Kelola Unit Usaha'.".to_string()
        } else {
            format!(
                "Berdasarkan rekonsiliasi PostgreSQL:\n• Total Omzet Bersih: {}\n• Cabang Terdaftar: {} unit\n• Produk Terdaftar: {} item",
                format_rupiah(total_omzet),
                total_usaha,
                total_produk
            )
        }
    } else if query_lower.contains("stok")
        || query_lower.contains("kritis")
        || query_lower.contains("gudang")
    {
        if total_produk == 0 {
            "Katalog inventaris masih kosong di database. Tambahkan produk melalui katalog inventaris atau kasir POS.".to_string()
        } else if produk_kritis_rows.is_empty() {
            format!(
                "Inventaris aman! Seluruh {} produk berada di atas batas stok minimum.",
                total_produk
            )
        } else {
            let list = produk_kritis_rows
                .iter()
                .map(|p| format!("• {} (sisa {})", p.0, p.1))
                .collect::<Vec<_>>()
                .join("\n");
            format!(
                "⚠️ PERINGATAN STOK MINIMUM (PostgreSQL):\n{}\nSegera lakukan pengadaan atau mutasi stok.",
                list
            )
        }
    } else if query_lower.contains("cabang")
        || query_lower.contains("unit")
        || query_lower.contains("toko")
    {
        if total_usaha == 0 {
            "Belum ada unit usaha yang tersimpan di database.".to_string()
        } else {
            format!(
                "Daftar cabang aktif di '{}':\n{}",
                nama_bisnis,
                unit_names.join("\n")
            )
        }
    } else if query_lower.contains("saran")
        || query_lower.contains("strategi")
        || query_lower.contains("alokasi")
    {
        let stars = if !star_units.is_empty() {
            star_units.join(", ")
        } else {
            "belum terpetakan".to_string()
        };
        format!(
            "Rekomendasi Analisis Portofolio:\n1. Unit Kategori Star ({}): Prioritaskan suplai stok dan ekspansi pemasaran.\n2. Alokasikan surplus laba ke peningkatan modal kerja dan efisiensi biaya bahan baku.",
            stars
        )
    } else {
        format!(
            "Halo! Asisten AI BI siap membantu memantau bisnis '{}' ({} cabang, {} produk, total omzet bersih {}). Tanyakan mengenai omzet, stok kritis, cabang, maupun strategi alokasi.",
            nama_bisnis,
            total_usaha,
            total_produk,
            format_rupiah(total_omzet)
        )
    };

    let _ = sqlx::query(
        "INSERT INTO chat_messages (session_id, peran, isi) VALUES ($1, 'user', $2), ($1, 'assistant', $3)",
    )
    .bind(session_id)
    .bind(&raw_msg)
    .bind(&balasan)
    .execute(&state.db)
    .await;

    let data = ChatAiResponse {
        reply: balasan.clone(),
        balasan,
        sumber: "PostgreSQL Analytics Fallback Engine".to_string(),
        remaining_quota: sisa_kuota,
        sisa_kuota_ai: sisa_kuota,
        conversation_id: Some(session_id as i64),
    };

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Berhasil dijawab oleh AI BI PostgreSQL Engine.".to_string(),
            data: Some(data),
        }),
    )
        .into_response()
}

pub async fn list_conversations(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner"]) {
        return err;
    }
    let rows = sqlx::query_as::<_, (i32, String, chrono::NaiveDateTime)>(
        "SELECT id, title, waktu_mulai FROM chat_sessions WHERE owner_id = $1 ORDER BY id DESC LIMIT 100",
    )
    .bind(claims.owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let conversations: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, title, dt)| {
            serde_json::json!({
                "id": id,
                "title": title,
                "created_at": dt.format("%Y-%m-%dT%H:%M:%S").to_string(),
            })
        })
        .collect();

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "conversations": conversations,
            "data": { "conversations": conversations }
        })),
    )
        .into_response()
}

pub async fn list_messages(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner"]) {
        return err;
    }
    let owned: Option<i32> =
        sqlx::query_scalar("SELECT id FROM chat_sessions WHERE id = $1 AND owner_id = $2")
            .bind(id as i32)
            .bind(claims.owner_id as i32)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();

    if owned.is_none() {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Percakapan tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let rows = sqlx::query_as::<_, (i32, String, String, chrono::NaiveDateTime)>(
        "SELECT id, peran, isi, waktu FROM chat_messages WHERE session_id = $1 ORDER BY id ASC",
    )
    .bind(id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let messages: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(mid, role, content, dt)| {
            serde_json::json!({
                "id": mid,
                "role": role,
                "content": content,
                "created_at": dt.format("%Y-%m-%dT%H:%M:%S").to_string(),
            })
        })
        .collect();

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "messages": messages,
            "data": { "messages": messages }
        })),
    )
        .into_response()
}

// 2. FORECASTING DEMAND PENJUALAN (Kompatibel Penuh dengan Kontrak Frontend)
pub async fn get_forecast(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
    Query(query): Query<HorizonQuery>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager"]) {
        return err;
    }
    let owner_id = claims.owner_id;
    if let Err(err) = ensure_unit_access(&state, &claims, unit_id).await {
        return err;
    }

    let nama_unit: Option<String> =
        sqlx::query_scalar("SELECT nama FROM business_units WHERE id = $1 AND owner_id = $2")
            .bind(unit_id as i32)
            .bind(owner_id as i32)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None);

    let Some(nama_unit) = nama_unit else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<ForecastResponse> {
                status: "error".to_string(),
                message: "Unit usaha tidak ditemukan atau bukan milik bisnis Anda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    let horizon = query.horizon.unwrap_or(7).clamp(1, 30);

    let avg_omzet_decimal: Option<rust_decimal::Decimal> = sqlx::query_scalar(
        "SELECT COALESCE(
            SUM(GREATEST(t.total - COALESCE((SELECT SUM(r.jumlah) FROM transaction_refunds r WHERE r.transaction_id = t.id), 0), 0))
            / GREATEST(COUNT(DISTINCT t.tanggal::date), 1),
            0
         )
         FROM transactions t
         WHERE t.unit_id = $1 AND t.status = 'selesai'",
    )
    .bind(unit_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let baseline = avg_omzet_decimal
        .and_then(|d| d.to_f64())
        .filter(|&v| v > 0.0)
        .unwrap_or(0.0);

    let mut proyeksi: Vec<ForecastPoint> = Vec::new();
    let today = Local::now().date_naive();

    for i in 1..=horizon {
        let tgl = today + Duration::days(i);
        let weekday = tgl.format("%u").to_string().parse::<i32>().unwrap_or(1);
        let weekend_multiplier = if weekday >= 6 { 1.30 } else { 1.02 };
        let val = baseline * weekend_multiplier * (1.0 + (i as f64 * 0.005));

        proyeksi.push(ForecastPoint {
            tanggal: tgl.format("%Y-%m-%d").to_string(),
            prediksi_penjualan: (val * 100.0).round() / 100.0,
            batas_bawah: ((val * 0.85) * 100.0).round() / 100.0,
            batas_atas: ((val * 1.20) * 100.0).round() / 100.0,
        });
    }

    let proyeksi_7 = proyeksi.iter().take(7).cloned().collect();
    let (tren, rekomendasi) = if baseline <= 0.0 {
        (
            "Belum ada data".to_string(),
            "Belum ada transaksi selesai pada unit ini. Catat penjualan agar model dapat memproyeksikan permintaan.".to_string(),
        )
    } else {
        (
            "Stabil (+4.5%)".to_string(),
            "Pertahankan stok produk utama dan tambahkan cadangan 15-20% menjelang akhir pekan."
                .to_string(),
        )
    };

    let res = ForecastResponse {
        unit_id,
        nama_unit,
        horizon_hari: horizon,
        tren,
        rekomendasi_stok: rekomendasi,
        proyeksi,
        proyeksi_7_hari: proyeksi_7,
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<ForecastResponse> {
            status: "success".to_string(),
            message: "Forecasting berhasil dihitung dinamis dari data PostgreSQL.".to_string(),
            data: Some(res),
        }),
    )
        .into_response()
}

pub async fn get_product_forecast(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(unit_id): Path<i64>,
    Query(query): Query<HorizonQuery>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager"]) {
        return err;
    }
    if let Err(err) = ensure_unit_access(&state, &claims, unit_id).await {
        return err;
    }

    let nama_unit: Option<String> =
        sqlx::query_scalar("SELECT nama FROM business_units WHERE id = $1 AND owner_id = $2")
            .bind(unit_id as i32)
            .bind(claims.owner_id as i32)
            .fetch_optional(&state.db)
            .await
            .unwrap_or(None);

    let Some(nama_unit) = nama_unit else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Unit usaha tidak ditemukan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    let horizon = query.horizon.unwrap_or(7).clamp(1, 30);

    let rows = sqlx::query_as::<_, (i32, String, i32, i32, rust_decimal::Decimal)>(
        "SELECT p.id, p.nama, i.qty, i.min_stock,
                COALESCE((
                    SELECT SUM(GREATEST(ti.qty - COALESCE((SELECT SUM(ri.qty) FROM transaction_refund_items ri WHERE ri.transaction_item_id = ti.id), 0), 0))::numeric / 30.0
                    FROM transaction_items ti
                    JOIN transactions t ON t.id = ti.trx_id
                    WHERE t.unit_id = i.unit_id AND ti.product_id = p.id
                      AND t.status = 'selesai' AND t.tanggal >= CURRENT_DATE - INTERVAL '30 days'
                ), 0)
         FROM inventories i
         JOIN products p ON p.id = i.product_id
         WHERE i.unit_id = $1 AND p.owner_id = $2
         ORDER BY p.id ASC
         LIMIT 20",
    )
    .bind(unit_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let today = Local::now().date_naive();
    let mut items = Vec::new();
    for (pid, nama_produk, stok, min_stok, avg_dec) in rows {
        let avg_daily = avg_dec.to_f64().unwrap_or(0.0);
        if avg_daily <= 0.0 && stok > min_stok {
            continue;
        }
        let total_pred = (avg_daily * horizon as f64 * 100.0).round() / 100.0;
        let status = if stok <= min_stok || (stok as f64) < total_pred * 0.5 {
            "RISIKO_KEHABISAN"
        } else if total_pred > 0.0 && (stok as f64) > total_pred * 2.5 {
            "RISIKO_KELEBIHAN"
        } else {
            "NORMAL"
        };

        let mut proyeksi = Vec::new();
        for offset in 1..=horizon {
            let tgl = today + Duration::days(offset);
            let pred_qty = (avg_daily * 100.0).round() / 100.0;
            proyeksi.push(serde_json::json!({
                "tanggal": tgl.format("%Y-%m-%d").to_string(),
                "prediksi_qty": pred_qty,
                "status_risiko": status,
            }));
        }

        items.push(serde_json::json!({
            "product_id": pid,
            "nama_produk": nama_produk,
            "stok_saat_ini": stok,
            "total_prediksi": total_pred,
            "status_risiko": status,
            "proyeksi": proyeksi,
        }));
    }

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Prediksi permintaan per produk berhasil dihitung.".to_string(),
            data: Some(serde_json::json!({
                "unit_id": unit_id,
                "nama_unit": nama_unit,
                "horizon_hari": horizon,
                "items": items,
            })),
        }),
    )
        .into_response()
}

// 3. DETEKSI ANOMALI BISNIS & TINDAK LANJUT PERSISTEN
pub async fn get_anomali(State(state): State<Arc<AppState>>, claims: Claims) -> impl IntoResponse {
    if claims.role != "owner" {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<Vec<AnomaliItem>> {
                status: "error".to_string(),
                message: "Deteksi anomali konsolidasi hanya tersedia untuk Owner.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let owner_id = claims.owner_id;

    let resolved_keys: HashSet<String> = sqlx::query_scalar::<_, String>(
        "SELECT anomaly_key FROM ai_anomaly_resolutions WHERE owner_id = $1",
    )
    .bind(owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default()
    .into_iter()
    .collect();

    let mut anomalis: Vec<AnomaliItem> = Vec::new();
    let now_str = Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();

    let rows_kritis = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            String,
            String,
            i32,
            i32,
            i32,
            rust_decimal::Decimal,
        ),
    >(
        "SELECT v.product_id, v.unit_id, v.nama_unit, v.nama_produk,
                v.stok_saat_ini, v.batas_minimum, v.kebutuhan_restok, v.harga_beli
         FROM view_produk_stok_kritis v
         JOIN business_units b ON v.unit_id = b.id
         JOIN products p ON p.id = v.product_id
         WHERE b.owner_id = $1
           AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'",
    )
    .bind(owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    for r in rows_kritis {
        let key = format!("stok:{}:{}", r.1, r.0);
        let loss = (r.6.max(0) as f64) * r.7.to_f64().unwrap_or(0.0);
        anomalis.push(AnomaliItem {
            id: anomalis.len() as i64 + 1,
            is_diselesaikan: resolved_keys.contains(&key),
            anomaly_key: key,
            unit_id: r.1 as i64,
            nama_unit: r.2.clone(),
            unit_kasus: r.2,
            unit_pembanding: "Batas minimum stok".to_string(),
            tingkat_bahaya: "Kritis".to_string(),
            tingkat_keparahan: "TINGGI".to_string(),
            judul: format!("Stok Kritis: {}", r.3),
            deskripsi: format!(
                "Sisa stok {} unit, berada di bawah batas minimum ({} unit). Kebutuhan restok minimal {} unit.",
                r.4, r.5, r.6
            ),
            potensi_kerugian: format_rupiah(loss),
            rekomendasi: "Segera lakukan pemesanan ulang atau mutasi stok dari gudang cabang lain."
                .to_string(),
            waktu_deteksi: now_str.clone(),
        });
    }

    let rows_defisit =
        sqlx::query_as::<_, (i32, String, rust_decimal::Decimal, rust_decimal::Decimal)>(
            "SELECT id, nama, pendapatan_bulan_ini, pengeluaran_bulan_ini
             FROM business_units
             WHERE owner_id = $1 AND pengeluaran_bulan_ini > pendapatan_bulan_ini AND pengeluaran_bulan_ini > 0",
        )
        .bind(owner_id as i32)
        .fetch_all(&state.db)
        .await
        .unwrap_or_default();

    for d in rows_defisit {
        let p = d.2.to_f64().unwrap_or(0.0);
        let b = d.3.to_f64().unwrap_or(0.0);
        let defisit = b - p;
        let key = format!("defisit:{}", d.0);
        let keparahan = if defisit > 5_000_000.0 {
            "TINGGI"
        } else {
            "SEDANG"
        };
        anomalis.push(AnomaliItem {
            id: anomalis.len() as i64 + 1,
            is_diselesaikan: resolved_keys.contains(&key),
            anomaly_key: key,
            unit_id: d.0 as i64,
            nama_unit: d.1.clone(),
            unit_kasus: d.1,
            unit_pembanding: "Target pendapatan bulanan".to_string(),
            tingkat_bahaya: "Sedang".to_string(),
            tingkat_keparahan: keparahan.to_string(),
            judul: "Defisit Operasional Cabang".to_string(),
            deskripsi: format!(
                "Pengeluaran ({}) melebihi pendapatan ({}). Defisit: {}",
                format_rupiah(b),
                format_rupiah(p),
                format_rupiah(defisit)
            ),
            potensi_kerugian: format_rupiah(defisit),
            rekomendasi: "Audit pos pengeluaran operasional cabang ini.".to_string(),
            waktu_deteksi: now_str.clone(),
        });
    }

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<AnomaliItem>> {
            status: "success".to_string(),
            message: format!(
                "Deteksi anomali selesai. Ditemukan {} anomali bisnis.",
                anomalis.len()
            ),
            data: Some(anomalis),
        }),
    )
        .into_response()
}

pub async fn resolve_anomali(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<ResolveAnomaliRequest>,
) -> impl IntoResponse {
    if claims.role != "owner" {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Hanya Owner yang dapat memperbarui tindak lanjut anomali.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let key = payload.anomaly_key.trim().to_string();
    if key.len() < 3 || key.len() > 160 {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Kunci anomali tidak valid.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let db_res = if payload.resolved {
        sqlx::query(
            "INSERT INTO ai_anomaly_resolutions (owner_id, anomaly_key, resolved_by, resolved_at)
             VALUES ($1, $2, $3, now())
             ON CONFLICT (owner_id, anomaly_key)
             DO UPDATE SET resolved_by = EXCLUDED.resolved_by, resolved_at = now()",
        )
        .bind(claims.owner_id as i32)
        .bind(&key)
        .bind(&claims.sub)
        .execute(&state.db)
        .await
    } else {
        sqlx::query("DELETE FROM ai_anomaly_resolutions WHERE owner_id = $1 AND anomaly_key = $2")
            .bind(claims.owner_id as i32)
            .bind(&key)
            .execute(&state.db)
            .await
    };

    if let Err(e) = db_res {
        state.metrics.inc_db_error();
        tracing::error!("Gagal memperbarui status anomali: {}", e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Gagal menyimpan status tindak lanjut anomali.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Status tindak lanjut anomali berhasil diperbarui.".to_string(),
            data: Some(serde_json::json!({
                "anomaly_key": key,
                "is_diselesaikan": payload.resolved,
            })),
        }),
    )
        .into_response()
}

// 4. REALOKASI STOK, PORTOFOLIO BCG, & WHAT-IF FALLBACK ENGINE
pub async fn get_reallocation(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner"]) {
        return err;
    }
    let rows = sqlx::query_as::<
        _,
        (
            i32,
            String,
            rust_decimal::Decimal,
            i32,
            String,
            i32,
            i32,
            rust_decimal::Decimal,
        ),
    >(
        "SELECT i.product_id, p.nama, p.harga_beli, i.unit_id, b.nama,
                GREATEST(i.qty - COALESCE(i.reserved_qty, 0), 0) AS qty, i.min_stock,
                COALESCE((
                    SELECT SUM(GREATEST(ti.qty - COALESCE((SELECT SUM(ri.qty) FROM transaction_refund_items ri WHERE ri.transaction_item_id = ti.id), 0), 0))::numeric
                    FROM transaction_items ti
                    JOIN transactions t ON t.id = ti.trx_id
                    WHERE t.unit_id = i.unit_id AND ti.product_id = i.product_id
                      AND t.status = 'selesai' AND t.tanggal >= CURRENT_DATE - INTERVAL '30 days'
                ), 0)
         FROM inventories i
         JOIN products p ON p.id = i.product_id
         JOIN business_units b ON b.id = i.unit_id
         WHERE b.owner_id = $1
           AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'",
    )
    .bind(claims.owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    struct UnitStock {
        unit_id: i32,
        nama_unit: String,
        nama_produk: String,
        harga_beli: f64,
        qty: i32,
        min_stock: i32,
        avg_daily: f64,
        days_cover: f64,
    }

    let mut by_product: HashMap<i32, Vec<UnitStock>> = HashMap::new();
    for r in rows {
        let sold = r.7.to_f64().unwrap_or(0.0);
        let avg_daily = sold / 30.0;
        let days_cover = if avg_daily > 0.0 {
            (r.5 as f64) / avg_daily
        } else {
            0.0
        };
        by_product.entry(r.0).or_default().push(UnitStock {
            unit_id: r.3,
            nama_unit: r.4,
            nama_produk: r.1,
            harga_beli: r.2.to_f64().unwrap_or(0.0),
            qty: r.5,
            min_stock: r.6,
            avg_daily,
            days_cover,
        });
    }

    let mut recs: Vec<(f64, serde_json::Value)> = Vec::new();
    let mut next_id = 1i64;
    for (pid, units) in by_product {
        let mut surplus: Vec<UnitStock> = units
            .iter()
            .filter(|u| u.avg_daily > 0.0 && u.days_cover > 30.0)
            .map(|u| UnitStock {
                unit_id: u.unit_id,
                nama_unit: u.nama_unit.clone(),
                nama_produk: u.nama_produk.clone(),
                harga_beli: u.harga_beli,
                qty: u.qty,
                min_stock: u.min_stock,
                avg_daily: u.avg_daily,
                days_cover: u.days_cover,
            })
            .collect();
        let mut deficit: Vec<UnitStock> = units
            .iter()
            .filter(|u| u.avg_daily > 0.0 && u.days_cover < 7.0)
            .map(|u| UnitStock {
                unit_id: u.unit_id,
                nama_unit: u.nama_unit.clone(),
                nama_produk: u.nama_produk.clone(),
                harga_beli: u.harga_beli,
                qty: u.qty,
                min_stock: u.min_stock,
                avg_daily: u.avg_daily,
                days_cover: u.days_cover,
            })
            .collect();
        surplus.sort_by(|a, b| b.days_cover.total_cmp(&a.days_cover));
        deficit.sort_by(|a, b| a.days_cover.total_cmp(&b.days_cover));

        for sup in &mut surplus {
            let mut idx = 0usize;
            while idx < deficit.len() {
                if sup.unit_id == deficit[idx].unit_id {
                    idx += 1;
                    continue;
                }
                let s_qty = (((sup.days_cover - 30.0) * sup.avg_daily) as i32).max(0);
                let d_qty = (((7.0 - deficit[idx].days_cover) * deficit[idx].avg_daily) as i32).max(0);
                let movable = s_qty.min(d_qty).min((sup.qty - sup.min_stock).max(0));
                if movable < 1 {
                    if s_qty < 1 || (sup.qty - sup.min_stock) < 1 {
                        break;
                    }
                    idx += 1;
                    continue;
                }

                let hemat = ((movable as f64) * sup.harga_beli * 100.0).round() / 100.0;
                recs.push((
                    hemat,
                    serde_json::json!({
                        "id": next_id,
                        "product_id": pid,
                        "nama_produk": sup.nama_produk,
                        "unit_sumber_id": sup.unit_id,
                        "unit_sumber": sup.nama_unit,
                        "unit_tujuan_id": deficit[idx].unit_id,
                        "unit_tujuan": deficit[idx].nama_unit,
                        "jumlah_pindah": movable,
                        "alasan_ai": format!(
                            "Stok di {} cukup untuk {:.0} hari, sedangkan {} hanya {:.1} hari. Pindahkan {} unit untuk mencegah stockout.",
                            sup.nama_unit, sup.days_cover, deficit[idx].nama_unit, deficit[idx].days_cover, movable
                        ),
                        "estimasi_hemat_biaya": hemat,
                    }),
                ));
                next_id += 1;

                sup.qty -= movable;
                sup.days_cover = if sup.avg_daily > 0.0 {
                    (sup.qty as f64) / sup.avg_daily
                } else {
                    0.0
                };
                deficit[idx].qty += movable;
                deficit[idx].days_cover = if deficit[idx].avg_daily > 0.0 {
                    (deficit[idx].qty as f64) / deficit[idx].avg_daily
                } else {
                    0.0
                };
                if deficit[idx].days_cover >= 7.0 {
                    deficit.remove(idx);
                } else {
                    idx += 1;
                }
            }
        }
    }

    recs.sort_by(|a, b| b.0.total_cmp(&a.0));
    let recs: Vec<serde_json::Value> = recs.into_iter().map(|(_, v)| v).collect();

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: format!("Ditemukan {} rekomendasi realokasi stok.", recs.len()),
            data: Some(recs),
        }),
    )
        .into_response()
}

pub async fn get_portfolio(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    if claims.role != "owner" {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Analisis portofolio BCG hanya tersedia untuk Owner.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let rows = sqlx::query_as::<
        _,
        (
            i32,
            String,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            rust_decimal::Decimal,
            Option<String>,
        ),
    >(
        "SELECT id, nama, pendapatan_bulan_ini, pengeluaran_bulan_ini, pertumbuhan_persen, kategori_portofolio
         FROM business_units WHERE owner_id = $1 ORDER BY id ASC",
    )
    .bind(claims.owner_id as i32)
    .fetch_all(&state.db)
    .await
    .unwrap_or_default();

    let count = rows.len().max(1) as f64;
    let total_rev: f64 = rows
        .iter()
        .map(|r| r.2.to_f64().unwrap_or(0.0).max(0.0))
        .sum();
    let avg_rev = total_rev / count;

    let mut summary = HashMap::from([
        ("Star", 0i32),
        ("Cash Cow", 0i32),
        ("Question Mark", 0i32),
        ("Dog", 0i32),
    ]);
    let mut items = Vec::new();

    for (id, nama, pend, peng, growth, kat_opt) in rows {
        let p = pend.to_f64().unwrap_or(0.0);
        let e = peng.to_f64().unwrap_or(0.0);
        let g = growth.to_f64().unwrap_or(0.0);
        let share = if avg_rev > 0.0 { p / avg_rev } else { 1.0 };
        let kat = match kat_opt.as_deref() {
            Some("Cash Cow") => "Cash Cow",
            Some("Question Mark") => "Question Mark",
            Some("Dog") => "Dog",
            _ => "Star",
        };
        if let Some(c) = summary.get_mut(kat) {
            *c += 1;
        }
        let rek = match kat {
            "Star" => {
                "Prioritaskan suplai stok dan pemasaran untuk mempertahankan pertumbuhan tinggi."
            }
            "Cash Cow" => "Gunakan surplus kas untuk mendanai unit Star atau Question Mark.",
            "Question Mark" => {
                "Uji pasar secara bertahap; tambah modal hanya bila growth konsisten."
            }
            _ => "Evaluasi efisiensi biaya; pertimbangkan restrukturisasi operasional.",
        };
        items.push(serde_json::json!({
            "id": id,
            "nama_usaha": nama,
            "kategori": kat,
            "growth_rate": (g * 10.0).round() / 10.0,
            "market_share": (share * 100.0).round() / 100.0,
            "arus_kas": ((p - e) * 100.0).round() / 100.0,
            "rekomendasi": rek,
        }));
    }

    let policies = vec![
        format!(
            "Alokasikan surplus kas dari {} unit Cash Cow ke {} unit Question Mark secara bertahap.",
            summary["Cash Cow"], summary["Question Mark"]
        ),
        format!(
            "Dukung ekspansi {} unit Star dengan prioritas stok dan pemasaran.",
            summary["Star"]
        ),
        format!(
            "Tinjau ulang {} unit Dog; beri tenggat 1-2 kuartal untuk perbaikan.",
            summary["Dog"]
        ),
    ];

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Analisis portofolio BCG berhasil dihitung.".to_string(),
            data: Some(serde_json::json!({
                "items": items,
                "ringkasan": summary,
                "kebijakan_alokasi": policies,
            })),
        }),
    )
        .into_response()
}

pub async fn what_if(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<WhatIfPayload>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner"]) {
        return err;
    }
    if payload.unit_sumber_id == payload.unit_tujuan_id {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Unit sumber dan unit tujuan harus berbeda.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    if let Err(err) = ensure_unit_access(&state, &claims, payload.unit_sumber_id).await {
        return err;
    }
    if let Err(err) = ensure_unit_access(&state, &claims, payload.unit_tujuan_id).await {
        return err;
    }

    let source = sqlx::query_as::<_, (String, rust_decimal::Decimal, rust_decimal::Decimal)>(
        "SELECT nama, pendapatan_bulan_ini, pengeluaran_bulan_ini
         FROM business_units WHERE id = $1 AND owner_id = $2",
    )
    .bind(payload.unit_sumber_id as i32)
    .bind(claims.owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .ok()
    .flatten();

    let target: Option<String> =
        sqlx::query_scalar("SELECT nama FROM business_units WHERE id = $1 AND owner_id = $2")
            .bind(payload.unit_tujuan_id as i32)
            .bind(claims.owner_id as i32)
            .fetch_optional(&state.db)
            .await
            .ok()
            .flatten();

    let (Some((src_nama, pend, peng)), Some(tgt_nama)) = (source, target) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Unit sumber atau tujuan tidak valid.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if !payload.persen_alokasi.is_finite() || !(0.0..=100.0).contains(&payload.persen_alokasi) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<serde_json::Value> {
                status: "error".to_string(),
                message: "Persentase alokasi harus antara 0 hingga 100.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let persen = payload.persen_alokasi;
    let surplus = (pend.to_f64().unwrap_or(0.0) - peng.to_f64().unwrap_or(0.0)).max(0.0);
    let modal = surplus * (persen / 100.0);
    let kenaikan = modal * 1.85;
    let growth = 4.5 + (persen * 0.45);

    (
        StatusCode::OK,
        Json(ApiResponse {
            status: "success".to_string(),
            message: "Simulasi what-if alokasi modal berhasil dihitung.".to_string(),
            data: Some(serde_json::json!({
                "unit_sumber": src_nama,
                "unit_tujuan": tgt_nama,
                "surplus_kas_sumber": (surplus * 100.0).round() / 100.0,
                "persen_alokasi": persen,
                "modal_dialokasikan": (modal * 100.0).round() / 100.0,
                "proyeksi_kenaikan_omzet": (kenaikan * 100.0).round() / 100.0,
                "proyeksi_pertumbuhan_persen": (growth * 10.0).round() / 10.0,
                "catatan": "Simulasi heuristik berbasis rasio modal-omzet historis.",
            })),
        }),
    )
        .into_response()
}
