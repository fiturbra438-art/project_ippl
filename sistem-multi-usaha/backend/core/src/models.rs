use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PeranPengguna {
    Owner,
    Manager,
    Kasir,
    #[serde(alias = "admin_gudang", alias = "admingudang", alias = "kepalagudang")]
    KepalaGudang,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PaketLangganan {
    Free,       // Maksimal 2 unit usaha, AI terbatas (20 kredit)
    Pro,        // Maksimal 5 unit usaha, AI forecasting & realokasi stok (250 kredit)
    Enterprise, // Unlimited unit usaha, AI full suite + BI Chatbot + Deteksi Anomali (99999 kredit)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KaryawanAccount {
    pub id: i64,
    pub owner_id: i64, // Terikat pada owner bisnis mana
    pub nama: String,
    pub email: String,
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    pub password_hash: String,
    pub peran: PeranPengguna,     // manager, kasir, kepala_gudang
    pub unit_akses_ids: Vec<i64>, // Unit mana saja yang boleh diakses karyawan ini
    pub is_active: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Claims {
    pub sub: String, // email
    pub user_id: i64,
    pub role: String,         // owner / manager / kasir / kepala_gudang
    pub owner_id: i64,        // id bisnis induk
    pub tier: Option<String>, // free / pro / enterprise (khusus owner)
    pub exp: usize,
}

// ==================== MODUL UNIT USAHA ====================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsahaModel {
    pub id: i64,
    pub owner_id: i64,
    pub nama: String,
    pub jenis_usaha: String,
    pub lokasi: String,
    pub kategori_portofolio: String, // Star, Cash Cow, Question Mark, Dog
    pub pendapatan_bulan_ini: f64,
    pub pengeluaran_bulan_ini: f64,
    pub pertumbuhan_persen: f64,
    pub status: bool,
    pub has_pos: bool, // true = kafe/retail dg kasir POS, false = gudang/grosir murni
}

// ==================== MODUL PRODUK & STOK ====================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProdukModel {
    pub id: i64,
    pub owner_id: i64,
    pub unit_id: i64,
    pub nama: String,
    pub sku: String,
    pub harga_beli: f64,
    pub harga_jual: f64,
    pub stok: i32,
    pub min_stok: i32,
    #[serde(default = "default_produk_tipe")]
    pub tipe: String, // "barang" | "jasa" | "rental"
    #[serde(default = "default_produk_satuan")]
    pub satuan: String, // "pcs" | "layanan" | "jam" | "hari" | "sesi"
}

fn default_produk_tipe() -> String {
    "barang".to_string()
}

fn default_produk_satuan() -> String {
    "pcs".to_string()
}

// ==================== MODUL TRANSAKSI & POS ====================
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum JenisTransaksi {
    Pemasukan,
    Pengeluaran,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemCheckout {
    pub produk_id: Option<i64>,
    pub nama_produk: String,
    pub tipe: Option<String>, // 'barang', 'rental', 'jasa'
    pub harga_satuan: f64,
    pub jumlah: i32,
    pub subtotal: f64,
    pub durasi: Option<i32>,
    pub unit_durasi: Option<String>,
    pub catatan: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransaksiModel {
    pub id: i64,
    pub owner_id: i64,
    pub unit_id: i64,
    pub nama_unit: String,
    pub tanggal: String,
    pub jenis: JenisTransaksi,
    pub kategori: String,
    pub jumlah: f64,
    pub keterangan: String,
    pub metode_pembayaran: Option<String>, // Tunai, QRIS, Transfer Bank
    pub items: Option<Vec<ItemCheckout>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StatusShift {
    Open,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShiftKasirModel {
    pub id: i64,
    pub unit_id: i64,
    pub kasir_id: i64,
    pub nama_kasir: String,
    pub modal_awal: f64,
    pub total_penjualan_tunai: f64,
    pub total_penjualan_non_tunai: f64,
    pub total_transaksi: i32,
    pub waktu_buka: String,
    pub waktu_tutup: Option<String>,
    pub status: StatusShift,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selisih: Option<f64>,
}

// ==================== LIFECYCLE ORDER RENTAL & JASA ====================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RentalServiceOrderModel {
    pub id: i64,
    pub trx_id: i64,
    pub unit_id: i64,
    pub product_id: Option<i64>,
    pub item_name: String,
    pub order_type: String, // 'rental', 'service'
    pub customer_name: Option<String>,
    pub start_time: String,
    pub expected_end_time: String,
    pub actual_end_time: Option<String>,
    pub duration: i32,
    pub duration_unit: String,
    pub qty: i32,
    pub status: String, // 'active', 'returned', 'overdue', 'queued', 'in_progress', 'ready', 'completed'
    pub assigned_staff: Option<String>,
    pub deposit_amount: f64,
    pub penalty_fee: f64,
    pub notes: Option<String>,
}

// ==================== MODUL GUDANG & PERMINTAAN STOK ====================
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StatusPermintaanStok {
    Pending,
    Disetujui,
    Ditolak,
    Selesai,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PermintaanStokModel {
    pub id: i64,
    pub owner_id: i64,
    pub unit_id: i64,
    #[serde(default)]
    pub product_id: Option<i64>,
    pub nama_unit: String,
    pub pemohon: String,
    pub nama_produk: String,
    pub jumlah_diminta: i32,
    pub alasan: String,
    pub waktu_pengajuan: String,
    pub status: StatusPermintaanStok,
    #[serde(default)]
    pub diproses_oleh: Option<String>,
    #[serde(default)]
    pub waktu_diproses: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StokOpnameModel {
    pub id: i64,
    pub owner_id: i64,
    pub unit_id: i64,
    pub product_id: i64,
    pub nama_unit: String,
    pub nama_produk: String,
    pub stok_sistem: i32,
    pub stok_fisik: i32,
    pub selisih: i32,
    pub alasan: String,
    pub tanggal: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum StatusTransfer {
    Pending,
    Ditolak,
    Disetujui,
    Dikirim,
    Diterima,
    Dibatalkan,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferStokModel {
    pub id: i64,
    pub owner_id: i64,
    pub unit_asal_id: i64,
    pub nama_unit_asal: String,
    pub unit_tujuan_id: i64,
    pub nama_unit_tujuan: String,
    pub produk_id: i64,
    pub nama_produk: String,
    pub jumlah: i32,
    pub waktu_kirim: String,
    pub waktu_terima: Option<String>,
    pub pemohon: Option<String>,
    pub disetujui_oleh: Option<String>,
    pub waktu_persetujuan: Option<String>,
    pub dikirim_oleh: Option<String>,
    pub waktu_pengiriman: Option<String>,
    pub diterima_oleh: Option<String>,
    pub alasan_penolakan: Option<String>,
    pub dibatalkan_oleh: Option<String>,
    pub waktu_pembatalan: Option<String>,
    pub status: StatusTransfer,
}

// ==================== REFUND / VOID ====================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefundItemModel {
    pub transaction_item_id: i64,
    pub product_id: Option<i64>,
    pub item_name: String,
    pub item_type: String,
    pub qty: i32,
    pub jumlah: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RefundModel {
    pub id: i64,
    pub transaction_id: i64,
    pub unit_id: i64,
    pub jenis: String,
    pub alasan: String,
    pub jumlah: f64,
    pub aktor: String,
    pub created_at: String,
    pub items: Vec<RefundItemModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransaksiItemDetailModel {
    pub id: i64,
    pub product_id: Option<i64>,
    pub item_name: String,
    pub item_type: String,
    pub qty: i32,
    pub harga_satuan: f64,
    pub subtotal: f64,
    pub refunded_qty: i32,
    pub refundable_qty: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransaksiDetailModel {
    pub id: i64,
    pub owner_id: i64,
    pub unit_id: i64,
    pub nama_unit: String,
    pub tanggal: String,
    pub total: f64,
    pub metode_bayar: String,
    pub status: String,
    pub customer_name: Option<String>,
    pub notes: Option<String>,
    pub items: Vec<TransaksiItemDetailModel>,
    pub refunds: Vec<RefundModel>,
    pub refunded_total: f64,
    pub refundable_total: f64,
}

// ==================== AUDIT LOG ====================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditLogModel {
    pub id: i64,
    pub owner_id: i64,
    pub aktor: String,
    pub role: String,
    pub aksi: String,
    pub modul: String,
    pub target: String,
    pub detail: String,
    pub waktu: String,
}
