-- ============================================================================
-- SQL DDL: TABEL UTAMA, VIEW, FUNCTION, TRIGGER & STORED PROCEDURE
-- Pola Desain: Prosedur Utama memanggil View, Function, dan Trigger otomatis
-- ============================================================================

-- ----------------------------------------------------------------------------
-- 0. TABEL UTAMA (CORE TABLES)
-- ----------------------------------------------------------------------------

CREATE TABLE IF NOT EXISTS users (
    id SERIAL PRIMARY KEY,
    owner_id INT REFERENCES users(id) ON DELETE CASCADE,
    nama VARCHAR(100) NOT NULL,
    email VARCHAR(150) NOT NULL UNIQUE,
    password_hash VARCHAR(255) NOT NULL,
    role VARCHAR(30) NOT NULL,
    aktif BOOLEAN NOT NULL DEFAULT true,
    nama_perusahaan VARCHAR(150),
    tier VARCHAR(30),
    kuota_unit_usaha INT,
    sisa_kuota_ai INT,
    is_2fa_active BOOLEAN DEFAULT true,
    secret_2fa VARCHAR(255),
    otp_code VARCHAR(10),
    otp_expires_at TIMESTAMP,
    otp_attempts INT NOT NULL DEFAULT 0,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS business_units (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    nama VARCHAR(100) NOT NULL,
    jenis_usaha VARCHAR(50) NOT NULL,
    lokasi VARCHAR(200),
    kategori_portofolio VARCHAR(30) DEFAULT 'Star',
    status BOOLEAN NOT NULL DEFAULT true,
    has_pos BOOLEAN NOT NULL DEFAULT true,
    pendapatan_bulan_ini NUMERIC(14,2) NOT NULL DEFAULT 0,
    pengeluaran_bulan_ini NUMERIC(14,2) NOT NULL DEFAULT 0,
    pertumbuhan_persen NUMERIC(8,2) NOT NULL DEFAULT 0,
    periode_omzet VARCHAR(7) NOT NULL DEFAULT to_char(CURRENT_DATE, 'YYYY-MM'),
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_business_units_owner_id ON business_units(owner_id);

CREATE TABLE IF NOT EXISTS user_units (
    user_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, unit_id)
);

CREATE TABLE IF NOT EXISTS products (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    sku VARCHAR(50) NOT NULL,
    nama VARCHAR(150) NOT NULL,
    kategori VARCHAR(80),
    harga_beli NUMERIC(14,2) NOT NULL,
    harga_jual NUMERIC(14,2) NOT NULL,
    satuan VARCHAR(20) NOT NULL DEFAULT 'pcs',
    created_at TIMESTAMP NOT NULL DEFAULT now(),
    CONSTRAINT uq_product_owner_sku UNIQUE (owner_id, sku)
);

CREATE INDEX IF NOT EXISTS ix_products_owner_id ON products(owner_id);

CREATE TABLE IF NOT EXISTS inventories (
    id SERIAL PRIMARY KEY,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    product_id INT NOT NULL REFERENCES products(id) ON DELETE CASCADE,
    qty INT NOT NULL DEFAULT 0 CHECK (qty >= 0),
    reserved_qty INT NOT NULL DEFAULT 0 CHECK (reserved_qty >= 0),
    min_stock INT NOT NULL DEFAULT 5,
    lokasi_rak VARCHAR(50),
    created_at TIMESTAMP NOT NULL DEFAULT now(),
    CONSTRAINT uq_inventory_unit_product UNIQUE (unit_id, product_id),
    CONSTRAINT ck_inventories_qty_ge_reserved CHECK (qty >= reserved_qty)
);

CREATE INDEX IF NOT EXISTS ix_inventories_unit_id ON inventories(unit_id);
CREATE INDEX IF NOT EXISTS ix_inventories_product_id ON inventories(product_id);

CREATE TABLE IF NOT EXISTS transactions (
    id SERIAL PRIMARY KEY,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    kasir_id INT REFERENCES users(id) ON DELETE SET NULL,
    tanggal TIMESTAMP NOT NULL DEFAULT now(),
    total NUMERIC(14,2) NOT NULL,
    metode_bayar VARCHAR(30) NOT NULL,
    status VARCHAR(30) NOT NULL DEFAULT 'selesai',
    customer_name VARCHAR(150),
    notes TEXT,
    operation_mode VARCHAR(30) DEFAULT 'fleksibel',
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_transactions_unit_tanggal ON transactions(unit_id, tanggal);

CREATE TABLE IF NOT EXISTS transaction_items (
    id SERIAL PRIMARY KEY,
    trx_id INT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    product_id INT REFERENCES products(id) ON DELETE SET NULL,
    item_name VARCHAR(150),
    item_type VARCHAR(30) DEFAULT 'barang',
    qty INT NOT NULL DEFAULT 1,
    harga_satuan NUMERIC(14,2) NOT NULL,
    harga_beli_saat_transaksi NUMERIC(14,2) NOT NULL DEFAULT 0,
    diskon NUMERIC(14,2) NOT NULL DEFAULT 0,
    subtotal NUMERIC(14,2) NOT NULL,
    rental_duration INT DEFAULT 1,
    duration_unit VARCHAR(20) DEFAULT 'jam',
    notes TEXT,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_transaction_items_trx_id ON transaction_items(trx_id);

CREATE TABLE IF NOT EXISTS transaction_refunds (
    id SERIAL PRIMARY KEY,
    transaction_id INT NOT NULL REFERENCES transactions(id) ON DELETE RESTRICT,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    idempotency_key VARCHAR(80) NOT NULL,
    jenis VARCHAR(20) NOT NULL CHECK (jenis IN ('refund', 'void')),
    UNIQUE (transaction_id, idempotency_key),
    status VARCHAR(20) NOT NULL DEFAULT 'selesai',
    alasan TEXT NOT NULL,
    jumlah NUMERIC(14,2) NOT NULL CHECK (jumlah > 0),
    aktor_id INT REFERENCES users(id) ON DELETE SET NULL,
    aktor VARCHAR(150) NOT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_transaction_refunds_transaction
    ON transaction_refunds(transaction_id, created_at);

CREATE TABLE IF NOT EXISTS transaction_refund_items (
    id SERIAL PRIMARY KEY,
    refund_id INT NOT NULL REFERENCES transaction_refunds(id) ON DELETE RESTRICT,
    transaction_item_id INT NOT NULL REFERENCES transaction_items(id) ON DELETE RESTRICT,
    product_id INT REFERENCES products(id) ON DELETE SET NULL,
    item_name VARCHAR(150) NOT NULL,
    item_type VARCHAR(30) NOT NULL,
    harga_beli_saat_refund NUMERIC(14,2) NOT NULL DEFAULT 0,
    qty INT NOT NULL CHECK (qty > 0),
    jumlah NUMERIC(14,2) NOT NULL CHECK (jumlah >= 0),
    UNIQUE (refund_id, transaction_item_id)
);

CREATE INDEX IF NOT EXISTS ix_transaction_refund_items_source
    ON transaction_refund_items(transaction_item_id);

CREATE TABLE IF NOT EXISTS cash_flows (
    id SERIAL PRIMARY KEY,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    tanggal DATE NOT NULL DEFAULT CURRENT_DATE,
    jenis VARCHAR(30) NOT NULL,
    kategori VARCHAR(80) NOT NULL,
    jumlah NUMERIC(14,2) NOT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_cash_flows_unit_tanggal ON cash_flows(unit_id, tanggal);

CREATE TABLE IF NOT EXISTS stock_movements (
    id SERIAL PRIMARY KEY,
    inventory_id INT NOT NULL REFERENCES inventories(id) ON DELETE CASCADE,
    tipe VARCHAR(30) NOT NULL,
    qty INT NOT NULL,
    tanggal TIMESTAMP NOT NULL DEFAULT now(),
    unit_asal_id INT REFERENCES business_units(id) ON DELETE SET NULL,
    unit_tujuan_id INT REFERENCES business_units(id) ON DELETE SET NULL,
    dicatat_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    status VARCHAR(20) NOT NULL DEFAULT 'diterima',
    waktu_terima TIMESTAMP,
    diminta_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    disetujui_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    waktu_persetujuan TIMESTAMP,
    dikirim_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    waktu_pengiriman TIMESTAMP,
    diterima_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    ditolak_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    waktu_penolakan TIMESTAMP,
    alasan_penolakan TEXT,
    dibatalkan_oleh INT REFERENCES users(id) ON DELETE SET NULL,
    waktu_pembatalan TIMESTAMP,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS stock_requests (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    product_id INT REFERENCES products(id) ON DELETE SET NULL,
    nama_unit VARCHAR(100) NOT NULL,
    pemohon VARCHAR(150) NOT NULL,
    nama_produk VARCHAR(150) NOT NULL,
    jumlah_diminta INT NOT NULL CHECK (jumlah_diminta > 0),
    alasan TEXT,
    waktu_pengajuan TIMESTAMP NOT NULL DEFAULT now(),
    status VARCHAR(30) NOT NULL DEFAULT 'pending',
    diproses_oleh VARCHAR(150),
    waktu_diproses TIMESTAMP
);

CREATE TABLE IF NOT EXISTS stock_opnames (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    product_id INT REFERENCES products(id) ON DELETE SET NULL,
    nama_unit VARCHAR(100) NOT NULL,
    nama_produk VARCHAR(150) NOT NULL,
    stok_sistem INT NOT NULL,
    stok_fisik INT NOT NULL,
    selisih INT NOT NULL,
    alasan TEXT,
    tanggal DATE NOT NULL DEFAULT CURRENT_DATE
);

CREATE TABLE IF NOT EXISTS cashier_shifts (
    id SERIAL PRIMARY KEY,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    kasir_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    nama_kasir VARCHAR(150) NOT NULL,
    modal_awal NUMERIC(14,2) NOT NULL,
    total_penjualan_tunai NUMERIC(14,2) NOT NULL DEFAULT 0,
    total_penjualan_non_tunai NUMERIC(14,2) NOT NULL DEFAULT 0,
    total_transaksi INT NOT NULL DEFAULT 0,
    waktu_buka TIMESTAMP NOT NULL DEFAULT now(),
    waktu_tutup TIMESTAMP,
    status VARCHAR(20) NOT NULL DEFAULT 'open'
);

CREATE TABLE IF NOT EXISTS audit_logs (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    aktor VARCHAR(150) NOT NULL,
    role VARCHAR(30) NOT NULL,
    aksi VARCHAR(100) NOT NULL,
    modul VARCHAR(100) NOT NULL,
    target VARCHAR(150) NOT NULL,
    detail TEXT NOT NULL,
    waktu TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_audit_logs_owner_waktu ON audit_logs(owner_id, waktu);
CREATE INDEX IF NOT EXISTS ix_audit_logs_owner_id_desc ON audit_logs(owner_id, id DESC);
CREATE UNIQUE INDEX IF NOT EXISTS uq_cashier_shifts_unit_open
    ON cashier_shifts(unit_id) WHERE status = 'open';
CREATE INDEX IF NOT EXISTS ix_cashier_shifts_unit_waktu
    ON cashier_shifts(unit_id, waktu_buka DESC);
CREATE INDEX IF NOT EXISTS ix_stock_movements_inventory_id ON stock_movements(inventory_id);
CREATE INDEX IF NOT EXISTS ix_stock_movements_transfer_asal
    ON stock_movements(unit_asal_id, id DESC) WHERE tipe = 'transfer';
CREATE INDEX IF NOT EXISTS ix_stock_movements_transfer_tujuan
    ON stock_movements(unit_tujuan_id, id DESC) WHERE tipe = 'transfer';
CREATE INDEX IF NOT EXISTS ix_stock_requests_owner_unit_id
    ON stock_requests(owner_id, unit_id, id DESC);
CREATE INDEX IF NOT EXISTS ix_stock_opnames_owner_unit_id
    ON stock_opnames(owner_id, unit_id, id DESC);
CREATE INDEX IF NOT EXISTS ix_transaction_items_product_id ON transaction_items(product_id);
CREATE INDEX IF NOT EXISTS ix_transaction_refunds_unit_created
    ON transaction_refunds(unit_id, created_at);
CREATE INDEX IF NOT EXISTS ix_transaction_refunds_owner_created
    ON transaction_refunds(owner_id, created_at);
CREATE INDEX IF NOT EXISTS ix_transactions_unit_status_tanggal
    ON transactions(unit_id, status, tanggal DESC);
CREATE INDEX IF NOT EXISTS ix_transactions_kasir_id ON transactions(kasir_id);
CREATE INDEX IF NOT EXISTS ix_user_units_unit_user ON user_units(unit_id, user_id);
CREATE INDEX IF NOT EXISTS ix_users_owner_id ON users(owner_id) WHERE owner_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS uq_users_lower_email ON users(LOWER(email));

CREATE TABLE IF NOT EXISTS chat_sessions (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title TEXT NOT NULL DEFAULT 'Percakapan',
    waktu_mulai TIMESTAMP NOT NULL DEFAULT now(),
    created_at TIMESTAMP NOT NULL DEFAULT now(),
    updated_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_chat_sessions_owner_id ON chat_sessions(owner_id, id DESC);

CREATE TABLE IF NOT EXISTS chat_messages (
    id SERIAL PRIMARY KEY,
    session_id INT NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
    peran VARCHAR(30) NOT NULL CHECK (peran IN ('user', 'assistant')),
    isi TEXT NOT NULL,
    sumber_data JSONB,
    waktu TIMESTAMP NOT NULL DEFAULT now(),
    created_at TIMESTAMP NOT NULL DEFAULT now(),
    updated_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_chat_messages_session_id ON chat_messages(session_id, id ASC);

CREATE TABLE IF NOT EXISTS ai_anomaly_resolutions (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    anomaly_key VARCHAR(160) NOT NULL,
    resolved_by VARCHAR(150) NOT NULL,
    resolved_at TIMESTAMP NOT NULL DEFAULT now(),
    UNIQUE (owner_id, anomaly_key)
);

CREATE INDEX IF NOT EXISTS ix_ai_anomaly_resolutions_owner ON ai_anomaly_resolutions(owner_id);

-- ----------------------------------------------------------------------------
-- 1. VIEW (Ringkasan Konsolidasi & Monitoring Keuangan)
-- ----------------------------------------------------------------------------

-- View A: Ringkasan Performa Cabang & Pendapatan Real-time (Pre-aggregated untuk hindari Cartesian product)
CREATE OR REPLACE VIEW view_ringkasan_unit_usaha AS
SELECT
    u.id AS unit_id,
    u.owner_id,
    u.nama AS nama_unit,
    u.jenis_usaha,
    u.lokasi,
    u.kategori_portofolio,
    u.has_pos,
    u.status,
    COALESCE(tx.total_omzet, 0) AS total_omzet,
    COALESCE(tx.total_transaksi, 0) AS total_transaksi,
    COALESCE(inv.total_item_terdaftar, 0) AS total_item_terdaftar,
    COALESCE(inv.jumlah_stok_kritis, 0) AS jumlah_stok_kritis
FROM business_units u
LEFT JOIN (
    SELECT
        unit_id,
        COALESCE(SUM(CASE WHEN status = 'selesai' THEN total ELSE 0 END), 0) AS total_omzet,
        COUNT(*) AS total_transaksi
    FROM transactions
    GROUP BY unit_id
) tx ON tx.unit_id = u.id
    LEFT JOIN (
        SELECT
            i.unit_id,
            COUNT(DISTINCT i.product_id) AS total_item_terdaftar,
            COALESCE(
                SUM(
                    CASE
                        WHEN LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa'
                             AND i.qty <= i.min_stock
                        THEN 1
                        ELSE 0
                    END
                ),
                0
            ) AS jumlah_stok_kritis
        FROM inventories i
        JOIN products p ON p.id = i.product_id
        GROUP BY i.unit_id
    ) inv ON inv.unit_id = u.id;

-- View B: Produk Kritis & Perlu Restok
CREATE OR REPLACE VIEW view_produk_stok_kritis AS
SELECT 
    i.id AS inventory_id,
    i.unit_id,
    u.nama AS nama_unit,
    p.id AS product_id,
    p.nama AS nama_produk,
    p.sku,
    p.harga_jual,
    p.harga_beli,
    i.qty AS stok_saat_ini,
    i.min_stock AS batas_minimum,
    (i.min_stock - i.qty) AS kebutuhan_restok
FROM inventories i
JOIN products p ON i.product_id = p.id
JOIN business_units u ON i.unit_id = u.id
WHERE i.qty <= i.min_stock
  AND LOWER(COALESCE(p.kategori, 'barang')) <> 'jasa';


-- ----------------------------------------------------------------------------
-- 2. FUNCTION (Fungsi Perhitungan, Validasi & Logic)
-- ----------------------------------------------------------------------------

-- Fungsi A: Validasi Ketersediaan Stok Bebas (qty - reserved_qty) dengan Row-Level Lock FOR UPDATE
CREATE OR REPLACE FUNCTION fn_cek_ketersediaan_stok(
    p_unit_id INT,
    p_product_id INT,
    p_qty INT
) RETURNS BOOLEAN AS $$
DECLARE
    v_stok_bebas INT;
BEGIN
    -- Menggunakan FOR UPDATE untuk mencegah Race Condition / Concurrency Conflict
    SELECT (qty - reserved_qty) INTO v_stok_bebas
    FROM inventories
    WHERE unit_id = p_unit_id AND product_id = p_product_id
    FOR UPDATE;

    IF v_stok_bebas IS NULL OR v_stok_bebas < p_qty THEN
        RETURN FALSE;
    END IF;
    RETURN TRUE;
END;
$$ LANGUAGE plpgsql;

-- Fungsi B: Hitung Total Keranjang Belanja dari JSON Item (Termasuk Diskon Item & Transaksi)
CREATE OR REPLACE FUNCTION fn_hitung_total_belanja(
    p_items JSONB,
    p_diskon_transaksi NUMERIC DEFAULT 0
) RETURNS NUMERIC(14,2) AS $$
DECLARE
    item JSONB;
    v_total NUMERIC(14,2) := 0;
    v_subtotal NUMERIC(14,2);
BEGIN
    FOR item IN SELECT * FROM jsonb_array_elements(p_items)
    LOOP
        -- Subtotal = harga satuan * qty - diskon item (tidak boleh negatif)
        v_subtotal := ((item->>'harga_satuan')::NUMERIC * (item->>'qty')::INT)
                      - COALESCE((item->>'diskon')::NUMERIC, 0);
        IF v_subtotal < 0 THEN
            v_subtotal := 0;
        END IF;
        v_total := v_total + v_subtotal;
    END LOOP;
    -- Kurangi diskon tingkat transaksi, lalu jaga agar total tidak negatif
    RETURN GREATEST(v_total - COALESCE(p_diskon_transaksi, 0), 0);
END;
$$ LANGUAGE plpgsql;


-- ----------------------------------------------------------------------------
-- 3. TRIGGER & TRIGGER FUNCTION (Otomatisasi Potong Stok & Audit)
-- ----------------------------------------------------------------------------

-- Trigger Function A: Otomatis Potong Stok saat Transaksi Baru Ditambahkan
CREATE OR REPLACE FUNCTION trg_fn_kurangi_stok_inventaris() 
RETURNS TRIGGER AS $$
DECLARE
    v_unit_id INT;
    v_inv_id INT;
BEGIN
    -- Jika product_id NULL/0 atau item bertipe 'jasa' (non-inventori), lewati pengurangan stok.
    -- Item 'barang' maupun 'rental' tetap mengurangi stok fisik karena aset keluar dari gudang.
    IF NEW.product_id IS NULL OR NEW.product_id <= 0 THEN
        RETURN NEW;
    END IF;

    IF LOWER(COALESCE(NEW.item_type, 'barang')) = 'jasa' THEN
        RETURN NEW;
    END IF;

    SELECT unit_id INTO v_unit_id FROM transactions WHERE id = NEW.trx_id;

    -- Kurangi kuantitas stok di tabel inventories
    UPDATE inventories 
    SET qty = qty - NEW.qty
    WHERE product_id = NEW.product_id AND unit_id = v_unit_id
    RETURNING id INTO v_inv_id;

    -- Catat riwayat pergerakan stok (tipe = 'keluar' sesuai check constraint ck_movement_unit_sesuai_tipe)
    IF v_inv_id IS NOT NULL THEN
        INSERT INTO stock_movements (inventory_id, tipe, qty, tanggal, unit_asal_id, unit_tujuan_id, created_at)
        VALUES (v_inv_id, 'keluar', NEW.qty, now(), v_unit_id, NULL, now());
    END IF;

    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_kurangi_stok_inventaris ON transaction_items;
CREATE TRIGGER trg_kurangi_stok_inventaris
AFTER INSERT ON transaction_items
FOR EACH ROW
EXECUTE FUNCTION trg_fn_kurangi_stok_inventaris();

-- Trigger Function B: Otomatis Update Omzet Unit Usaha saat Transaksi Berhasil (dengan Reset Periode Bulanan)
CREATE OR REPLACE FUNCTION trg_fn_update_omzet_unit() 
RETURNS TRIGGER AS $$
DECLARE
    v_periode_trx VARCHAR(7);
BEGIN
    IF NEW.status = 'selesai' THEN
        v_periode_trx := to_char(COALESCE(NEW.tanggal, now()), 'YYYY-MM');
        UPDATE business_units 
        SET 
            pendapatan_bulan_ini = CASE 
                WHEN COALESCE(periode_omzet, '') = v_periode_trx THEN COALESCE(pendapatan_bulan_ini, 0) + NEW.total
                WHEN v_periode_trx > COALESCE(periode_omzet, '') THEN NEW.total
                ELSE COALESCE(pendapatan_bulan_ini, 0)
            END,
            pengeluaran_bulan_ini = CASE 
                WHEN COALESCE(periode_omzet, '') = v_periode_trx THEN COALESCE(pengeluaran_bulan_ini, 0)
                WHEN v_periode_trx > COALESCE(periode_omzet, '') THEN 0
                ELSE COALESCE(pengeluaran_bulan_ini, 0)
            END,
            periode_omzet = CASE
                WHEN v_periode_trx >= COALESCE(periode_omzet, '') THEN v_periode_trx
                ELSE periode_omzet
            END
        WHERE id = NEW.unit_id;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_update_omzet_unit ON transactions;
CREATE TRIGGER trg_update_omzet_unit
AFTER INSERT ON transactions
FOR EACH ROW
EXECUTE FUNCTION trg_fn_update_omzet_unit();


-- ----------------------------------------------------------------------------
-- 4. STORED PROCEDURES (TITIK PANGGIL TUNGGAL DARI APLIKASI)
-- Aplikasi Backend Rust HANYA PERLU MEMANGGIL PROCEDURE INI ("CALL sp_...")
-- ----------------------------------------------------------------------------

-- PROSEDUR 1: CHECKOUT KASIR FLEKSIBEL (Mendukung Retail, Sewa/Rental, Jasa, & Ad-hoc Kustom)
CREATE OR REPLACE PROCEDURE sp_proses_checkout_kasir(
    IN p_unit_id INT,
    IN p_kasir_id INT,
    IN p_metode_bayar VARCHAR,
    IN p_items JSONB,
    IN p_customer_name VARCHAR,
    IN p_notes TEXT,
    IN p_operation_mode VARCHAR,
    IN p_diskon_nominal NUMERIC,
    OUT p_trx_id INT,
    OUT p_total_bayar NUMERIC(14,2),
    OUT p_status_out VARCHAR,
    OUT p_pesan_out TEXT
)
AS $$
DECLARE
    item JSONB;
    agg_item RECORD;
    v_prod_id INT;
    v_qty INT;
    v_harga NUMERIC(14,2);
    v_harga_beli NUMERIC(14,2);
    v_diskon_item NUMERIC(14,2);
    v_subtotal NUMERIC(14,2);
    v_unit_ada BOOLEAN;
    v_is_tunai BOOLEAN;
    v_tipe VARCHAR(30);
    v_custom_nama VARCHAR(150);
    v_durasi INT;
    v_unit_durasi VARCHAR(20);
    v_catatan TEXT;
BEGIN
    -- 1. Validasi Keberadaan Unit & Status POS Aktif
    SELECT has_pos INTO v_unit_ada FROM business_units WHERE id = p_unit_id AND status = true;
    IF v_unit_ada IS NULL THEN
        p_status_out := 'error';
        p_pesan_out := 'Unit usaha tidak ditemukan atau sedang non-aktif!';
        RETURN;
    END IF;
    IF NOT v_unit_ada THEN
        p_status_out := 'error';
        p_pesan_out := 'Fitur Kasir POS sedang dinonaktifkan pada unit usaha ini.';
        RETURN;
    END IF;

    -- 2. Validasi Ketersediaan Stok Bebas teragregasi per product_id dengan urutan lock deterministik
    FOR agg_item IN
        SELECT
            (elem->>'product_id')::INT AS product_id,
            SUM(COALESCE((elem->>'qty')::BIGINT, 1)) AS total_qty
        FROM jsonb_array_elements(p_items) AS elem
        LEFT JOIN products p ON p.id = (elem->>'product_id')::INT
        WHERE COALESCE((elem->>'product_id')::INT, 0) > 0
          AND LOWER(COALESCE(
                CASE WHEN LOWER(COALESCE(p.kategori, '')) IN ('barang', 'rental', 'jasa') THEN p.kategori ELSE NULL END,
                elem->>'tipe',
                'barang'
              )) IN ('barang', 'rental')
        GROUP BY (elem->>'product_id')::INT
        ORDER BY (elem->>'product_id')::INT ASC
    LOOP
        IF agg_item.total_qty <= 0
           OR agg_item.total_qty > 2147483647
           OR NOT fn_cek_ketersediaan_stok(p_unit_id, agg_item.product_id, agg_item.total_qty::INT) THEN
            p_status_out := 'error';
            p_pesan_out := 'Gagal: Stok bebas untuk produk ID #' || agg_item.product_id || ' tidak mencukupi!';
            RETURN;
        END IF;
    END LOOP;

    -- 3. Hitung Total Pembelian via FUNCTION fn_hitung_total_belanja (termasuk diskon)
    p_total_bayar := fn_hitung_total_belanja(p_items, COALESCE(p_diskon_nominal, 0));

    -- 4. Buat Master Transaksi (Memicu TRIGGER trg_update_omzet_unit)
    INSERT INTO transactions (
        unit_id, kasir_id, tanggal, total, metode_bayar, status,
        customer_name, notes, operation_mode, created_at
    ) VALUES (
        p_unit_id, p_kasir_id, now(), p_total_bayar, p_metode_bayar, 'selesai',
        NULLIF(BTRIM(COALESCE(p_customer_name, '')), ''),
        NULLIF(BTRIM(COALESCE(p_notes, '')), ''),
        COALESCE(NULLIF(BTRIM(p_operation_mode), ''), 'fleksibel'),
        now()
    )
    RETURNING id INTO p_trx_id;

    -- 5. Masukkan Detail Item (Mendukung Produk Fisik, Rental, Jasa, atau Custom)
    FOR item IN SELECT * FROM jsonb_array_elements(p_items)
    LOOP
        v_prod_id := NULLIF(COALESCE((item->>'product_id')::INT, 0), 0);
        v_qty := COALESCE((item->>'qty')::INT, 1);
        v_harga := (item->>'harga_satuan')::NUMERIC;
        v_harga_beli := 0;
        v_tipe := COALESCE(item->>'tipe', 'barang');
        IF v_prod_id IS NOT NULL THEN
            SELECT
                COALESCE(harga_beli, 0),
                CASE
                    WHEN LOWER(COALESCE(kategori, '')) = 'jasa' THEN 'jasa'
                    WHEN LOWER(COALESCE(kategori, '')) = 'rental' THEN 'rental'
                    ELSE 'barang'
                END
            INTO v_harga_beli, v_tipe
            FROM products
            WHERE id = v_prod_id;
        END IF;
        v_diskon_item := COALESCE((item->>'diskon')::NUMERIC, 0);
        v_subtotal := GREATEST((v_harga * v_qty) - v_diskon_item, 0);
        v_custom_nama := item->>'nama';
        v_durasi := COALESCE((item->>'durasi')::INT, 1);
        v_unit_durasi := item->>'unit_durasi';
        v_catatan := item->>'catatan';

        INSERT INTO transaction_items (
             trx_id, product_id, item_name, item_type, qty, harga_satuan, harga_beli_saat_transaksi, diskon, subtotal, rental_duration, duration_unit, notes, created_at
         ) VALUES (
            p_trx_id, 
            v_prod_id, 
            v_custom_nama, 
            v_tipe, 
             v_qty,
             v_harga,
             COALESCE(v_harga_beli, 0),
             v_diskon_item,
            v_subtotal, 
            v_durasi, 
            v_unit_durasi, 
            v_catatan, 
            now()
        );

        -- Otomatis buat entri pelacakan aktif jika item adalah Rental atau Jasa
        IF LOWER(v_tipe) = 'rental' THEN
            INSERT INTO rental_service_orders (
                trx_id, unit_id, product_id, item_name, order_type, customer_name,
                start_time, expected_end_time, duration, duration_unit, qty, status, notes, created_at
            ) VALUES (
                p_trx_id,
                p_unit_id,
                v_prod_id,
                COALESCE(v_custom_nama, 'Barang Sewa'),
                'rental',
                NULLIF(BTRIM(COALESCE(p_customer_name, '')), ''),
                now(),
                CASE 
                    WHEN LOWER(v_unit_durasi) = 'hari' THEN now() + (v_durasi || ' days')::INTERVAL
                    WHEN LOWER(v_unit_durasi) = 'minggu' THEN now() + (v_durasi || ' weeks')::INTERVAL
                    WHEN LOWER(v_unit_durasi) = 'bulan' THEN now() + (v_durasi || ' months')::INTERVAL
                    WHEN LOWER(v_unit_durasi) = 'menit' THEN now() + (v_durasi || ' minutes')::INTERVAL
                    ELSE now() + (v_durasi || ' hours')::INTERVAL
                END,
                v_durasi,
                COALESCE(v_unit_durasi, 'hari'),
                v_qty,
                'active',
                v_catatan,
                now()
            );
        ELSIF LOWER(v_tipe) = 'jasa' THEN
            INSERT INTO rental_service_orders (
                trx_id, unit_id, product_id, item_name, order_type, customer_name,
                start_time, expected_end_time, duration, duration_unit, qty, status, notes, created_at
            ) VALUES (
                p_trx_id,
                p_unit_id,
                v_prod_id,
                COALESCE(v_custom_nama, 'Layanan Jasa'),
                'service',
                NULLIF(BTRIM(COALESCE(p_customer_name, '')), ''),
                now(),
                CASE 
                    WHEN LOWER(v_unit_durasi) = 'hari' THEN now() + (v_durasi || ' days')::INTERVAL
                    WHEN LOWER(v_unit_durasi) = 'minggu' THEN now() + (v_durasi || ' weeks')::INTERVAL
                    WHEN LOWER(v_unit_durasi) = 'bulan' THEN now() + (v_durasi || ' months')::INTERVAL
                    WHEN LOWER(v_unit_durasi) = 'menit' THEN now() + (v_durasi || ' minutes')::INTERVAL
                    ELSE now() + (v_durasi || ' hours')::INTERVAL
                END,
                v_durasi,
                COALESCE(v_unit_durasi, 'hari'),
                v_qty,
                'in_progress',
                v_catatan,
                now()
            );
        END IF;
    END LOOP;

    -- 6. Update Shift Kasir Aktif
    v_is_tunai := (LOWER(p_metode_bayar) LIKE '%tunai%' OR LOWER(p_metode_bayar) LIKE '%cash%');
    UPDATE cashier_shifts
    SET 
        total_penjualan_tunai = total_penjualan_tunai + CASE WHEN v_is_tunai THEN p_total_bayar ELSE 0 END,
        total_penjualan_non_tunai = total_penjualan_non_tunai + CASE WHEN NOT v_is_tunai THEN p_total_bayar ELSE 0 END,
        total_transaksi = total_transaksi + 1
    WHERE unit_id = p_unit_id AND status = 'open';

    -- 7. Catat ke Audit Trail
    INSERT INTO audit_logs (owner_id, aktor, role, aksi, modul, target, detail, waktu)
    VALUES (
        (SELECT owner_id FROM business_units WHERE id = p_unit_id),
        (SELECT COALESCE(nama, 'Kasir') FROM users WHERE id = p_kasir_id),
        'kasir',
        'Checkout POS',
        'Kasir',
        'Unit #' || p_unit_id,
        'Transaksi #' || p_trx_id || ' sukses senilai Rp ' || p_total_bayar || ' via ' || p_metode_bayar,
        now()
    );

    p_status_out := 'success';
    p_pesan_out := 'Transaksi checkout kasir berhasil diselesaikan!';
END;
$$ LANGUAGE plpgsql;


-- PROSEDUR 2: BUKA SHIFT KASIR (Atomik terhadap uq_cashier_shifts_unit_open)
CREATE OR REPLACE PROCEDURE sp_buka_shift_kasir(
    IN p_unit_id INT,
    IN p_kasir_id INT,
    IN p_nama_kasir VARCHAR,
    IN p_modal_awal NUMERIC(14,2),
    OUT p_shift_id INT,
    OUT p_status_out VARCHAR,
    OUT p_pesan_out TEXT
)
AS $$
BEGIN
    BEGIN
        INSERT INTO cashier_shifts (
            unit_id, kasir_id, nama_kasir, modal_awal, total_penjualan_tunai, total_penjualan_non_tunai, total_transaksi, waktu_buka, status
        ) VALUES (
            p_unit_id, p_kasir_id, p_nama_kasir, p_modal_awal, 0, 0, 0, now(), 'open'
        ) RETURNING id INTO p_shift_id;
    EXCEPTION WHEN unique_violation THEN
        p_shift_id := NULL;
        p_status_out := 'error';
        p_pesan_out := 'Masih ada shift kasir yang terbuka pada unit ini. Tutup shift terlebih dahulu.';
        RETURN;
    END;

    p_status_out := 'success';
    p_pesan_out := 'Shift kasir berhasil dibuka dengan modal awal Rp ' || p_modal_awal;
END;
$$ LANGUAGE plpgsql;


-- PROSEDUR 3: TUTUP SHIFT KASIR (Dengan Row-Level Lock FOR UPDATE)
CREATE OR REPLACE PROCEDURE sp_tutup_shift_kasir(
    IN p_shift_id INT,
    IN p_uang_fisik_laci NUMERIC(14,2),
    OUT p_selisih NUMERIC(14,2),
    OUT p_status_out VARCHAR,
    OUT p_pesan_out TEXT
)
AS $$
DECLARE
    v_shift RECORD;
    v_total_seharusnya NUMERIC(14,2);
BEGIN
    SELECT * INTO v_shift
    FROM cashier_shifts
    WHERE id = p_shift_id AND status = 'open'
    FOR UPDATE;

    IF NOT FOUND THEN
        p_status_out := 'error';
        p_pesan_out := 'Shift kasir tidak ditemukan atau sudah ditutup!';
        RETURN;
    END IF;

    v_total_seharusnya := v_shift.modal_awal + v_shift.total_penjualan_tunai;
    p_selisih := p_uang_fisik_laci - v_total_seharusnya;

    UPDATE cashier_shifts
    SET waktu_tutup = now(), status = 'closed'
    WHERE id = p_shift_id;

    p_status_out := 'success';
    p_pesan_out := 'Shift kasir berhasil ditutup. Total transaksi: ' || v_shift.total_transaksi || ', Selisih laci kas: Rp ' || p_selisih;
END;
$$ LANGUAGE plpgsql;


-- PROSEDUR 4: MUTASI / TRANSFER STOK ANTAR CABANG
CREATE OR REPLACE PROCEDURE sp_transfer_stok_antar_unit(
    IN p_unit_asal_id INT,
    IN p_unit_tujuan_id INT,
    IN p_product_id INT,
    IN p_qty INT,
    IN p_operator_id INT,
    OUT p_status_out VARCHAR,
    OUT p_pesan_out TEXT
)
AS $$
BEGIN
    -- Validasi stok asal via Function
    IF NOT fn_cek_ketersediaan_stok(p_unit_asal_id, p_product_id, p_qty) THEN
        p_status_out := 'error';
        p_pesan_out := 'Stok di unit asal tidak mencukupi untuk transfer!';
        RETURN;
    END IF;

    -- 1. Kurangi stok unit asal
    UPDATE inventories 
    SET qty = qty - p_qty
    WHERE unit_id = p_unit_asal_id AND product_id = p_product_id;

    -- 2. Tambah stok unit tujuan (Insert jika belum ada, Update jika sudah ada)
    INSERT INTO inventories (unit_id, product_id, qty, min_stock, created_at)
    VALUES (p_unit_tujuan_id, p_product_id, p_qty, 5, now())
    ON CONFLICT (unit_id, product_id)
    DO UPDATE SET qty = inventories.qty + p_qty;

    -- 3. Catat Riwayat Transfer (tipe = 'transfer' sesuai check constraint ck_movement_unit_sesuai_tipe)
    INSERT INTO stock_movements (inventory_id, tipe, qty, tanggal, unit_asal_id, unit_tujuan_id, dicatat_oleh, created_at)
    SELECT id, 'transfer', p_qty, now(), p_unit_asal_id, p_unit_tujuan_id, p_operator_id, now()
    FROM inventories
    WHERE unit_id = p_unit_asal_id AND product_id = p_product_id
    LIMIT 1;

    p_status_out := 'success';
    p_pesan_out := 'Transfer ' || p_qty || ' unit produk berhasil dipindahkan.';
END;
$$ LANGUAGE plpgsql;


-- ----------------------------------------------------------------------------
-- 5. TABEL LIFECYCLE ORDER RENTAL & JASA
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS rental_service_orders (
    id SERIAL PRIMARY KEY,
    trx_id INT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    product_id INT REFERENCES products(id) ON DELETE SET NULL,
    item_name VARCHAR(150) NOT NULL,
    order_type VARCHAR(30) NOT NULL, -- 'rental', 'service'
    customer_name VARCHAR(150),
    start_time TIMESTAMP NOT NULL DEFAULT now(),
    expected_end_time TIMESTAMP NOT NULL,
    actual_end_time TIMESTAMP,
    duration INT NOT NULL DEFAULT 1,
    duration_unit VARCHAR(20) NOT NULL DEFAULT 'jam',
    qty INT NOT NULL DEFAULT 1,
    status VARCHAR(30) NOT NULL, -- Rental: 'active', 'returned', 'overdue' | Jasa: 'queued', 'in_progress', 'ready', 'completed'
    assigned_staff VARCHAR(100),
    deposit_amount NUMERIC(14,2) DEFAULT 0,
    penalty_fee NUMERIC(14,2) DEFAULT 0,
    notes TEXT,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_rental_service_unit_status ON rental_service_orders(unit_id, status);
CREATE INDEX IF NOT EXISTS ix_rental_service_product_active ON rental_service_orders(product_id, status);

-- ----------------------------------------------------------------------------
-- 5b. TABEL KONFIGURASI QRIS GOBIZ PER-UNIT & SESI PEMBAYARAN QRIS KASIR
-- ----------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS unit_gobiz_configs (
    id SERIAL PRIMARY KEY,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id INT NOT NULL UNIQUE REFERENCES business_units(id) ON DELETE CASCADE,
    qris_static_string TEXT,
    gobiz_phone VARCHAR(30),
    gobiz_merchant_id VARCHAR(80),
    gobiz_merchant_name VARCHAR(150),
    access_token_enc TEXT,
    refresh_token_enc TEXT,
    otp_token_enc TEXT,
    otp_requested_at TIMESTAMP,
    auth_status VARCHAR(30) NOT NULL DEFAULT 'unconfigured'
        CHECK (auth_status IN ('unconfigured', 'otp_pending', 'connected', 'expired')),
    poll_interval_secs INT NOT NULL DEFAULT 6 CHECK (poll_interval_secs >= 5),
    last_error TEXT,
    last_polled_at TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT now(),
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_unit_gobiz_configs_owner ON unit_gobiz_configs(owner_id);

CREATE TABLE IF NOT EXISTS qris_payments (
    id BIGSERIAL PRIMARY KEY,
    payment_code VARCHAR(40) NOT NULL UNIQUE,
    owner_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    unit_id INT NOT NULL REFERENCES business_units(id) ON DELETE CASCADE,
    kasir_id INT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    base_amount NUMERIC(14,2) NOT NULL CHECK (base_amount > 0),
    unique_code INT NOT NULL CHECK (unique_code BETWEEN 0 AND 99),
    total_amount NUMERIC(14,2) NOT NULL CHECK (total_amount > 0),
    qris_payload TEXT NOT NULL,
    cart_snapshot JSONB NOT NULL,
    status VARCHAR(20) NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'paid', 'expired', 'cancelled', 'failed')),
    gobiz_merchant_id VARCHAR(120),
    gobiz_tx_id VARCHAR(120) UNIQUE,
    trx_id INT REFERENCES transactions(id) ON DELETE SET NULL,
    confirmed_by VARCHAR(30),
    stock_reserved BOOLEAN NOT NULL DEFAULT false,
    expires_at TIMESTAMP NOT NULL,
    paid_at TIMESTAMP,
    created_at TIMESTAMP NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ix_qris_payments_owner ON qris_payments(owner_id);
CREATE INDEX IF NOT EXISTS ix_qris_payments_unit_status ON qris_payments(unit_id, status, expires_at);
CREATE INDEX IF NOT EXISTS ix_qris_payments_status_expires
    ON qris_payments(status, expires_at)
    WHERE status = 'pending';
CREATE UNIQUE INDEX IF NOT EXISTS uq_qris_pending_merchant_amount
    ON qris_payments(owner_id, COALESCE(gobiz_merchant_id, 'unit:' || unit_id::text), total_amount)
    WHERE status = 'pending';
CREATE INDEX IF NOT EXISTS ix_qris_payments_trx_id
    ON qris_payments(trx_id) WHERE trx_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_unit_gobiz_configs_merchant
    ON unit_gobiz_configs(gobiz_merchant_id) WHERE gobiz_merchant_id IS NOT NULL;
CREATE INDEX IF NOT EXISTS ix_rental_service_orders_trx_id
    ON rental_service_orders(trx_id);

-- ----------------------------------------------------------------------------
-- 6. SEED DATA DEFAULT (DATABASE SAMPLE DATA)
-- Hanya di-insert jika database masih kosong untuk keperluan uji coba awal
-- ----------------------------------------------------------------------------
DO $$
DECLARE
    v_owner_id INT;
    v_unit_toko INT;
    v_unit_rental INT;
    v_unit_jasa INT;
    v_prod_kopi INT;
    v_prod_snack INT;
    v_prod_kamera INT;
    v_prod_ps5 INT;
    v_prod_cuci INT;
    v_prod_servis INT;
BEGIN
    -- Cek jika tabel users belum memiliki owner
    IF NOT EXISTS (SELECT 1 FROM users WHERE role = 'owner') THEN
        INSERT INTO users (nama, email, password_hash, role, aktif, nama_perusahaan, tier, kuota_unit_usaha, sisa_kuota_ai)
        VALUES (
            'Pemilik Usaha',
            'owner@multi-usaha.com',
            '$2b$12$e8Ym1oKq/150gJvhY1rYze750E6Z.7eQZ4N0R6jXzRzM4J3iFwYmi', -- password default jika diperlukan
            'owner',
            true,
            'PT Multi Niaga Nusantara',
            'pro',
            10,
            250
        ) RETURNING id INTO v_owner_id;

        -- 1. Cabang Minimart / Toko Retail
        INSERT INTO business_units (owner_id, nama, jenis_usaha, lokasi, kategori_portofolio, status, has_pos, pendapatan_bulan_ini, pengeluaran_bulan_ini, pertumbuhan_persen)
        VALUES (v_owner_id, 'Minimart Cabang Merdeka', 'Retail & Kelontong', 'Jl. Merdeka No. 10', 'Star', true, true, 4500000.00, 1500000.00, 12.5)
        RETURNING id INTO v_unit_toko;

        -- 2. Cabang Rental / Penyewaan
        INSERT INTO business_units (owner_id, nama, jenis_usaha, lokasi, kategori_portofolio, status, has_pos, pendapatan_bulan_ini, pengeluaran_bulan_ini, pertumbuhan_persen)
        VALUES (v_owner_id, 'Multi Rental Studio & Game', 'Rental & Penyewaan', 'Jl. Sudirman No. 45', 'Cash Cow', true, true, 6200000.00, 1800000.00, 8.4)
        RETURNING id INTO v_unit_rental;

        -- 3. Cabang Jasa & Servis
        INSERT INTO business_units (owner_id, nama, jenis_usaha, lokasi, kategori_portofolio, status, has_pos, pendapatan_bulan_ini, pengeluaran_bulan_ini, pertumbuhan_persen)
        VALUES (v_owner_id, 'QuickFix Servis & Laundry', 'Jasa & Reparasi', 'Jl. Pemuda No. 8', 'Question Mark', true, true, 3100000.00, 950000.00, 15.2)
        RETURNING id INTO v_unit_jasa;

        -- Produk Retail
        INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
        VALUES (v_owner_id, 'RET-001', 'Kopi Arabika 250gr', 'Minuman', 25000.00, 45000.00, 'pcs')
        RETURNING id INTO v_prod_kopi;

        INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
        VALUES (v_owner_id, 'RET-002', 'Keripik Kentang Renyah', 'Makanan', 10000.00, 18000.00, 'pcs')
        RETURNING id INTO v_prod_snack;

        -- Produk Rental (Aset Sewa)
        INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
        VALUES (v_owner_id, 'RNT-001', 'Kamera Sony Alpha Mirrorless', 'Elektronik Rental', 8500000.00, 150000.00, 'hari')
        RETURNING id INTO v_prod_kamera;

        INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
        VALUES (v_owner_id, 'RNT-002', 'PlayStation 5 Console + 2 Stick', 'Rental Game', 9000000.00, 25000.00, 'jam')
        RETURNING id INTO v_prod_ps5;

        -- Produk Jasa
        INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
        VALUES (v_owner_id, 'JSA-001', 'Cuci & Deep Clean Sepatu', 'Perawatan', 5000.00, 35000.00, 'pasang')
        RETURNING id INTO v_prod_cuci;

        INSERT INTO products (owner_id, sku, nama, kategori, harga_beli, harga_jual, satuan)
        VALUES (v_owner_id, 'JSA-002', 'Servis AC & Cuci Freon', 'Jasa Servis', 20000.00, 85000.00, 'unit')
        RETURNING id INTO v_prod_servis;

        -- Masukkan ke Inventori Cabang Terkait
        INSERT INTO inventories (unit_id, product_id, qty, min_stock, lokasi_rak)
        VALUES 
            (v_unit_toko, v_prod_kopi, 45, 10, 'Rak Minuman A1'),
            (v_unit_toko, v_prod_snack, 60, 15, 'Rak Snack B2'),
            (v_unit_rental, v_prod_kamera, 3, 1, 'Lemari Khusus L1'),
            (v_unit_rental, v_prod_ps5, 4, 1, 'Meja Konsol K1'),
            (v_unit_jasa, v_prod_cuci, 999, 10, 'Area Cuci'),
            (v_unit_jasa, v_prod_servis, 999, 5, 'Area Teknisi');
    END IF;
END $$;
