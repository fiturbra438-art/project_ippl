use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use crate::auth::{accessible_unit_ids, ensure_roles, ensure_unit_access, hash_password_async};
use crate::models::{AuditLogModel, Claims, KaryawanAccount, PeranPengguna};
use crate::schemas::{ApiResponse, CreateKaryawanRequest, UpdateKaryawanRequest};
use crate::state::AppState;

// 1. LIST KARYAWAN (Dari tabel PostgreSQL `users`)
pub async fn list_karyawan(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager"]) {
        return err;
    }
    let owner_id = claims.owner_id;

    let rows = sqlx::query_as::<_, (i32, Option<i32>, String, String, String, String, bool)>(
        "SELECT id, owner_id, nama, email, password_hash, role, aktif
         FROM users
         WHERE role != 'owner' AND owner_id = $1
         ORDER BY id ASC",
    )
    .bind(owner_id as i32)
    .fetch_all(&state.db)
    .await;

    let users = match rows {
        Ok(u) => u,
        Err(err) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memuat daftar karyawan owner #{}: {}", owner_id, err);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<Vec<KaryawanAccount>> {
                    status: "error".to_string(),
                    message: "Gagal memuat daftar karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let user_ids: Vec<i32> = users.iter().map(|u| u.0).collect();
    let mut units_by_user: HashMap<i32, Vec<i64>> = HashMap::new();
    if !user_ids.is_empty() {
        let unit_rows: Vec<(i32, i64)> = match sqlx::query_as(
            "SELECT user_id, unit_id::bigint
             FROM user_units
             WHERE user_id = ANY($1)
             ORDER BY user_id ASC, unit_id ASC",
        )
        .bind(&user_ids)
        .fetch_all(&state.db)
        .await
        {
            Ok(rows) => rows,
            Err(err) => {
                state.metrics.inc_db_error();
                tracing::error!(
                    "Gagal memuat unit_akses_ids karyawan owner #{}: {}",
                    owner_id,
                    err
                );
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<Vec<KaryawanAccount>> {
                        status: "error".to_string(),
                        message: "Gagal memuat hak akses unit karyawan.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        };

        for (uid, unit_id) in unit_rows {
            units_by_user.entry(uid).or_default().push(unit_id);
        }
    }

    let manager_unit_scope: Option<HashSet<i64>> = if claims.role == "manager" {
        match accessible_unit_ids(&state, &claims).await {
            Ok(ids) => Some(ids.into_iter().map(|id| id as i64).collect()),
            Err(err) => return err,
        }
    } else {
        None
    };

    let mut hasil: Vec<KaryawanAccount> = Vec::with_capacity(users.len());
    for u in users {
        let unit_ids = units_by_user.remove(&u.0).unwrap_or_default();

        if let Some(allowed_units) = &manager_unit_scope {
            if u.5 == "manager"
                || unit_ids.is_empty()
                || !unit_ids.iter().all(|uid| allowed_units.contains(uid))
            {
                continue;
            }
        }

        hasil.push(KaryawanAccount {
            id: u.0 as i64,
            owner_id: u.1.map(|oid| oid as i64).unwrap_or(owner_id),
            nama: u.2,
            email: u.3,
            password_hash: u.4,
            peran: match u.5.as_str() {
                "manager" => PeranPengguna::Manager,
                "kepala_gudang" | "admin_gudang" => PeranPengguna::KepalaGudang,
                _ => PeranPengguna::Kasir,
            },
            unit_akses_ids: unit_ids,
            is_active: u.6,
        });
    }

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<KaryawanAccount>> {
            status: "success".to_string(),
            message: format!(
                "Berhasil mengambil {} akun karyawan dari database.",
                hasil.len()
            ),
            data: Some(hasil),
        }),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
async fn ensure_manager_target_in_scope(
    state: &AppState,
    claims: &Claims,
    target_user_id: i64,
) -> Result<(), axum::response::Response> {
    if claims.role != "manager" {
        return Ok(());
    }
    let target_units: Vec<i64> = sqlx::query_scalar(
        "SELECT unit_id::bigint FROM user_units WHERE user_id = $1",
    )
    .bind(target_user_id as i32)
    .fetch_all(&state.db)
    .await
    .map_err(|_| {
        state.metrics.inc_db_error();
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Gagal memverifikasi cakupan unit karyawan.".to_string(),
                data: None,
            }),
        )
            .into_response()
    })?;

    if target_units.is_empty() {
        return Err((
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Manager tidak berwenang mengelola karyawan tanpa penugasan unit."
                    .to_string(),
                data: None,
            }),
        )
            .into_response());
    }

    for uid in target_units {
        ensure_unit_access(state, claims, uid).await?;
    }
    Ok(())
}

// 2. TAMBAH KARYAWAN (Tersimpan Permanen ke PostgreSQL `users` & `user_units`)
pub async fn create_karyawan(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Json(payload): Json<CreateKaryawanRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager"]) {
        return err;
    }
    let owner_id = claims.owner_id;
    let aktor_nama = claims.sub.clone();

    if matches!(payload.peran, PeranPengguna::Owner) {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<KaryawanAccount> {
                status: "error".to_string(),
                message: "Tidak dapat membuat akun karyawan dengan peran Owner.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if claims.role == "manager" && matches!(payload.peran, PeranPengguna::Manager) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<KaryawanAccount> {
                status: "error".to_string(),
                message: "Manager tidak dapat membuat akun Manager lain.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let unique_unit_ids: Vec<i64> = payload
        .unit_akses_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    if payload.password.len() < 10 || unique_unit_ids.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(ApiResponse::<KaryawanAccount> {
                status: "error".to_string(),
                message: "Password minimal 10 karakter dan minimal satu unit harus dipilih."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }
    let password_hash = match hash_password_async(payload.password.clone()).await {
        Ok(h) => h,
        Err(e) => {
            tracing::error!("Gagal mengenkripsi password karyawan: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<KaryawanAccount> {
                    status: "error".to_string(),
                    message: "Gagal mengenkripsi kata sandi karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    for uid in &unique_unit_ids {
        if let Err(err) = ensure_unit_access(&state, &claims, *uid).await {
            return err;
        }
    }
    let role_str = match payload.peran {
        PeranPengguna::Manager => "manager",
        PeranPengguna::Kasir => "kasir",
        PeranPengguna::KepalaGudang => "kepala_gudang",
        PeranPengguna::Owner => unreachable!(),
    };

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi create_karyawan: {}", e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<KaryawanAccount> {
                    status: "error".to_string(),
                    message: "Gagal memproses pendaftaran karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let user_row: Result<(i32,), sqlx::Error> = sqlx::query_as(
        "INSERT INTO users (owner_id, nama, email, password_hash, role, aktif, created_at)
         VALUES ($1, $2, $3, $4, $5, true, now())
         RETURNING id",
    )
    .bind(owner_id as i32)
    .bind(&payload.nama)
    .bind(&payload.email)
    .bind(&password_hash)
    .bind(role_str)
    .fetch_one(&mut *tx)
    .await;

    let user_id = match user_row {
        Ok(r) => r.0,
        Err(e) => {
            let _ = tx.rollback().await;
            tracing::error!("Gagal mendaftarkan karyawan: {}", e);
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<KaryawanAccount> {
                    status: "error".to_string(),
                    message: "Gagal mendaftarkan karyawan atau email sudah digunakan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    // Hubungkan karyawan ke unit usaha di tabel `user_units` secara atomik
    for uid in &unique_unit_ids {
        if let Err(e) = sqlx::query("INSERT INTO user_units (user_id, unit_id) VALUES ($1, $2)")
            .bind(user_id)
            .bind(*uid as i32)
            .execute(&mut *tx)
            .await
        {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!(
                "Gagal menetapkan akses unit #{} untuk karyawan baru #{}: {}",
                uid,
                user_id,
                e
            );
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<KaryawanAccount> {
                    status: "error".to_string(),
                    message: "Gagal menetapkan hak akses unit karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    // Catat Audit Trail dalam transaksi yang sama
    if let Err(e) = sqlx::query(
        "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
         VALUES ($1, $2, $3, 'Daftarkan Karyawan', 'Pengguna', $4, $5, now())",
    )
    .bind(owner_id as i32)
    .bind(&aktor_nama)
    .bind(&claims.role)
    .bind(&payload.nama)
    .bind(format!(
        "Membuat akun karyawan {} sebagai {}",
        payload.email, role_str
    ))
    .execute(&mut *tx)
    .await
    {
        let _ = tx.rollback().await;
        state.metrics.inc_db_error();
        tracing::error!("Gagal mencatat audit log pendaftaran karyawan: {}", e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<KaryawanAccount> {
                status: "error".to_string(),
                message: "Gagal menyelesaikan pendaftaran karyawan.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    if let Err(e) = tx.commit().await {
        state.metrics.inc_db_error();
        tracing::error!("Gagal commit pendaftaran karyawan #{}: {}", user_id, e);
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<KaryawanAccount> {
                status: "error".to_string(),
                message: "Gagal menyimpan akun karyawan baru.".to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    let new_karyawan = KaryawanAccount {
        id: user_id as i64,
        owner_id,
        nama: payload.nama,
        email: payload.email,
        password_hash,
        peran: payload.peran,
        unit_akses_ids: unique_unit_ids,
        is_active: true,
    };

    (
        StatusCode::CREATED,
        Json(ApiResponse::<KaryawanAccount> {
            status: "success".to_string(),
            message: "Karyawan baru berhasil didaftarkan.".to_string(),
            data: Some(new_karyawan),
        }),
    )
        .into_response()
}

// 3. UPDATE KARYAWAN
pub async fn update_karyawan(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
    Json(payload): Json<UpdateKaryawanRequest>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager"]) {
        return err;
    }
    let owner_id = claims.owner_id;

    if claims.role == "manager" && (payload.peran.is_some() || payload.is_active.is_some()) {
        return (
            StatusCode::FORBIDDEN,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Manager tidak dapat mengubah role atau status aktif karyawan."
                    .to_string(),
                data: None,
            }),
        )
            .into_response();
    }

    // Pastikan user adalah karyawan milik owner_id ini
    // Periksa keberadaan karyawan dan perannya
    let target_role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM users WHERE id = $1 AND owner_id = $2 AND role != 'owner'",
    )
    .bind(id as i32)
    .bind(owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let Some(target_role) = target_role else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Karyawan tidak ditemukan atau Anda tidak memiliki hak akses.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if let Some(peran) = &payload.peran {
        if matches!(peran, PeranPengguna::Owner) {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Tidak dapat mengubah peran karyawan menjadi Owner.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }

    // Manager tidak boleh mengubah sesama Manager, mengangkat Manager, atau mengelola karyawan cabang lain
    if claims.role == "manager" {
        if target_role == "manager" {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Manager tidak berwenang mengedit akun Manager lain.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        if let Some(peran) = &payload.peran {
            if matches!(peran, PeranPengguna::Manager) {
                return (
                    StatusCode::FORBIDDEN,
                    Json(ApiResponse::<()> {
                        status: "error".to_string(),
                        message: "Manager tidak dapat menaikkan jabatan menjadi Manager."
                            .to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
        if let Err(err) = ensure_manager_target_in_scope(&state, &claims, id).await {
            return err;
        }
    }

    let normalized_unit_ids: Option<Vec<i64>> = payload.unit_akses_ids.as_ref().map(|ids| {
        ids.iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    });

    if let Some(unit_ids) = &normalized_unit_ids {
        if unit_ids.is_empty() {
            return (
                StatusCode::BAD_REQUEST,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Minimal satu unit harus dipilih.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        for uid in unit_ids {
            if let Err(err) = ensure_unit_access(&state, &claims, *uid).await {
                return err;
            }
        }
    }
    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memulai perubahan karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    };
    if let Some(nama) = &payload.nama {
        if let Err(_) = sqlx::query("UPDATE users SET nama = $1 WHERE id = $2 AND owner_id = $3")
            .bind(nama)
            .bind(id as i32)
            .bind(owner_id as i32)
            .execute(&mut *tx)
            .await
        {
            let _ = tx.rollback().await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(peran) = &payload.peran {
        let role_str = match peran {
            PeranPengguna::Manager => "manager",
            PeranPengguna::KepalaGudang => "kepala_gudang",
            _ => "kasir",
        };
        if let Err(_) = sqlx::query("UPDATE users SET role = $1 WHERE id = $2 AND owner_id = $3")
            .bind(role_str)
            .bind(id as i32)
            .bind(owner_id as i32)
            .execute(&mut *tx)
            .await
        {
            let _ = tx.rollback().await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui role karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(active) = payload.is_active {
        if let Err(_) = sqlx::query("UPDATE users SET aktif = $1 WHERE id = $2 AND owner_id = $3")
            .bind(active)
            .bind(id as i32)
            .bind(owner_id as i32)
            .execute(&mut *tx)
            .await
        {
            let _ = tx.rollback().await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui status karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    }
    if let Some(unit_ids) = &normalized_unit_ids {
        if let Err(_) = sqlx::query("DELETE FROM user_units WHERE user_id = $1")
            .bind(id as i32)
            .execute(&mut *tx)
            .await
        {
            let _ = tx.rollback().await;
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal memperbarui unit akses.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        for uid in unit_ids {
            if let Err(_) = sqlx::query("INSERT INTO user_units (user_id, unit_id) VALUES ($1, $2)")
                .bind(id as i32)
                .bind(*uid as i32)
                .execute(&mut *tx)
                .await
            {
                let _ = tx.rollback().await;
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<()> {
                        status: "error".to_string(),
                        message: "Gagal memperbarui unit akses.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }
        }
    }
    if let Err(_) = tx.commit().await {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Gagal menyimpan perubahan karyawan.".to_string(),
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
                "Akses dan posisi karyawan #{} berhasil diperbarui di PostgreSQL.",
                id
            ),
            data: None,
        }),
    )
        .into_response()
}

// 4. HAPUS KARYAWAN
pub async fn delete_karyawan(
    State(state): State<Arc<AppState>>,
    claims: Claims,
    Path(id): Path<i64>,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner", "manager"]) {
        return err;
    }
    let owner_id = claims.owner_id;

    // Periksa target sebelum menghapus
    let target_role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM users WHERE id = $1 AND owner_id = $2 AND role != 'owner'",
    )
    .bind(id as i32)
    .bind(owner_id as i32)
    .fetch_optional(&state.db)
    .await
    .unwrap_or(None);

    let Some(target_role) = target_role else {
        return (
            StatusCode::NOT_FOUND,
            Json(ApiResponse::<()> {
                status: "error".to_string(),
                message: "Karyawan tidak ditemukan atau Anda tidak memiliki hak akses.".to_string(),
                data: None,
            }),
        )
            .into_response();
    };

    if claims.role == "manager" {
        if target_role == "manager" {
            return (
                StatusCode::FORBIDDEN,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Manager tidak berwenang menghapus sesama Manager.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
        if let Err(err) = ensure_manager_target_in_scope(&state, &claims, id).await {
            return err;
        }
    }

    let mut tx = match state.db.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            state.metrics.inc_db_error();
            tracing::error!("Gagal memulai transaksi hapus karyawan #{}: {}", id, e);
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal menghapus akun karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response();
        }
    };

    let res = sqlx::query("DELETE FROM users WHERE id = $1 AND role != 'owner' AND owner_id = $2")
        .bind(id as i32)
        .bind(owner_id as i32)
        .execute(&mut *tx)
        .await;

    match res {
        Ok(result) if result.rows_affected() > 0 => {
            let _ = sqlx::query(
                "INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
                 VALUES ($1, $2, $3, 'Hapus Karyawan', 'Pengguna', $4, $5, now())",
            )
            .bind(owner_id as i32)
            .bind(&claims.sub)
            .bind(&claims.role)
            .bind(format!("Karyawan #{}", id))
            .bind(format!("Menghapus akun karyawan #{} (role: {})", id, target_role))
            .execute(&mut *tx)
            .await;

            if let Err(e) = tx.commit().await {
                state.metrics.inc_db_error();
                tracing::error!("Gagal commit hapus karyawan #{}: {}", id, e);
                return (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(ApiResponse::<()> {
                        status: "error".to_string(),
                        message: "Gagal menghapus akun karyawan.".to_string(),
                        data: None,
                    }),
                )
                    .into_response();
            }

            (
                StatusCode::OK,
                Json(ApiResponse::<()> {
                    status: "success".to_string(),
                    message: format!("Akun karyawan #{} berhasil dihapus dari database.", id),
                    data: None,
                }),
            )
                .into_response()
        }
        Ok(_) => {
            let _ = tx.rollback().await;
            (
                StatusCode::NOT_FOUND,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Akun karyawan tidak ditemukan atau sudah dihapus.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
        Err(e) => {
            let _ = tx.rollback().await;
            state.metrics.inc_db_error();
            tracing::error!("Gagal menghapus karyawan #{}: {}", id, e);
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(ApiResponse::<()> {
                    status: "error".to_string(),
                    message: "Gagal menghapus akun karyawan.".to_string(),
                    data: None,
                }),
            )
                .into_response()
        }
    }
}

// 5. LIST AUDIT TRAIL / LOG AKTIVITAS (Dari tabel PostgreSQL `audit_logs`)
pub async fn list_audit_logs(
    State(state): State<Arc<AppState>>,
    claims: Claims,
) -> impl IntoResponse {
    if let Err(err) = ensure_roles(&claims, &["owner"]) {
        return err;
    }
    let owner_id = claims.owner_id;

    let rows = sqlx::query_as::<
        _,
        (
            i32,
            i32,
            String,
            String,
            String,
            String,
            String,
            String,
            chrono::NaiveDateTime,
        ),
    >(
        "SELECT id, owner_id, aktor, role, aksi, modul, target, detail, waktu
         FROM audit_logs
         WHERE owner_id = $1
         ORDER BY id DESC
         LIMIT 100",
    )
    .bind(owner_id as i32)
    .fetch_all(&state.db)
    .await;

    let hasil: Vec<AuditLogModel> = match rows {
        Ok(list) => list
            .into_iter()
            .map(|r| AuditLogModel {
                id: r.0 as i64,
                owner_id: r.1 as i64,
                aktor: r.2,
                role: r.3,
                aksi: r.4,
                modul: r.5,
                target: r.6,
                detail: r.7,
                waktu: r.8.format("%Y-%m-%d %H:%M").to_string(),
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    (
        StatusCode::OK,
        Json(ApiResponse::<Vec<AuditLogModel>> {
            status: "success".to_string(),
            message: format!(
                "Berhasil mengambil {} catatan audit log dari PostgreSQL.",
                hasil.len()
            ),
            data: Some(hasil),
        }),
    )
        .into_response()
}
