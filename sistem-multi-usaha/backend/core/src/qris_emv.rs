use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use rand::RngCore;
use sha2::{Digest, Sha256};

/// Menghitung CRC-16/CCITT-FALSE (polynomial 0x1021, initial value 0xFFFF)
/// sesuai standar EMVCo QRIS & identik dengan `crc.crc16ccitt` di `kavionn/gobiz-payment`.
pub fn crc16_ccitt(data: &[u8]) -> String {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    format!("{:04X}", crc)
}

/// Memvalidasi string QRIS statis milik merchant sebelum disimpan atau dikonversi.
pub fn validate_static_qris(raw: &str) -> Result<String, String> {
    let cleaned: String = raw.trim().chars().filter(|c| !c.is_control()).collect();
    if cleaned.len() < 40 {
        return Err(
            "String QRIS terlalu pendek. Pastikan Anda menempelkan hasil scan QRIS statis lengkap."
                .to_string(),
        );
    }
    if !cleaned.starts_with("000201") {
        return Err(
            "Format QRIS tidak valid: string harus diawali dengan header EMVCo '000201'."
                .to_string(),
        );
    }
    if !cleaned.contains("5802ID") {
        return Err(
            "Format QRIS tidak valid: kode negara Indonesia ('5802ID') tidak ditemukan."
                .to_string(),
        );
    }

    if !cleaned.is_ascii() {
        return Err(
            "Format QRIS tidak valid: string QRIS EMVCo hanya boleh berisi karakter ASCII."
                .to_string(),
        );
    }

    // Validasi checksum CRC16 jika 4 karakter CRC sudah terlampir setelah '6304'
    if cleaned.ends_with("6304") {
        return Ok(cleaned);
    }
    if cleaned.len() >= 8 {
        let prefix = &cleaned[..cleaned.len() - 4];
        let provided_crc = &cleaned[cleaned.len() - 4..];
        if prefix.ends_with("6304") {
            let expected_crc = crc16_ccitt(prefix.as_bytes());
            if !provided_crc.eq_ignore_ascii_case(&expected_crc) {
                return Err(format!(
                    "Checksum CRC16 QRIS tidak cocok (terbaca {}, seharusnya {}). Pastikan string QRIS utuh.",
                    provided_crc.to_uppercase(),
                    expected_crc
                ));
            }
            return Ok(cleaned);
        }
    }

    Err("Format QRIS tidak valid: tag checksum '6304' tidak ditemukan di akhir string.".to_string())
}

/// Menghapus tag top-level EMVCo tertentu (mis. Tag '54' nominal lama) agar tidak terjadi duplikasi tag.
fn strip_top_level_tag(payload: &str, target_tag: &str) -> String {
    if !payload.is_ascii() {
        return payload.to_string();
    }
    let bytes = payload.as_bytes();
    let mut out = String::with_capacity(payload.len());
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let tag = &payload[i..i + 2];
        let len_str = &payload[i + 2..i + 4];
        if tag == "63" && i + 4 == bytes.len() {
            out.push_str(&payload[i..]);
            i = bytes.len();
            break;
        }
        let Ok(len) = len_str.parse::<usize>() else {
            return payload.to_string();
        };
        let end = i + 4 + len;
        if end > bytes.len() {
            return payload.to_string();
        }
        if tag != target_tag {
            out.push_str(&payload[i..end]);
        }
        i = end;
    }
    if i < bytes.len() {
        out.push_str(&payload[i..]);
    }
    out
}

/// Mengubah string QRIS statis menjadi QRIS dinamis dengan nominal Rupiah bulat.
/// Porting langsung dari `buildDynamicQris` pada `kavionn/gobiz-payment/demo.js`.
pub fn build_dynamic_qris(static_qris: &str, amount_rupiah: i64) -> Result<String, String> {
    if amount_rupiah <= 0 {
        return Err("Nominal QRIS harus lebih besar dari Rp 0.".to_string());
    }
    let validated = validate_static_qris(static_qris)?;

    let without_crc = if validated.ends_with("6304") {
        validated.as_str()
    } else {
        &validated[..validated.len() - 4]
    };

    // Ubah Point of Initiation Method dari statis (010211) ke dinamis (010212) dan hapus Tag 54 lama bila ada
    let step1_raw = if without_crc.contains("010211") {
        without_crc.replacen("010211", "010212", 1)
    } else {
        without_crc.to_string()
    };
    let step1 = strip_top_level_tag(&step1_raw, "54");

    let (before, after) = step1.split_once("5802ID").ok_or_else(|| {
        "Format QRIS tidak valid — segmen '5802ID' tidak ditemukan.".to_string()
    })?;

    let amount_str = amount_rupiah.to_string();
    if amount_str.len() > 13 {
        return Err("Nominal QRIS melebihi batas panjang standar EMVCo (13 digit).".to_string());
    }
    let nominal_field = format!("54{:02}{}", amount_str.len(), amount_str);
    let raw_payload = format!("{}{}5802ID{}", before, nominal_field, after);
    let checksum = crc16_ccitt(raw_payload.as_bytes());
    Ok(format!("{}{}", raw_payload, checksum))
}

fn derive_aes_key(key_material: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"multi-usaha-gobiz-token-key-v1:");
    hasher.update(key_material.as_bytes());
    let digest = hasher.finalize();
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);
    key
}

/// Mengenkripsi rahasia (token GoBiz / OTP token) menggunakan AES-256-GCM sebelum disimpan ke DB.
pub fn encrypt_secret(plaintext: &str, key_material: &str) -> Result<String, String> {
    let key = derive_aes_key(key_material);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| format!("Gagal menginisialisasi cipher enkripsi: {}", e))?;

    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);

    let ciphertext = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("Gagal mengenkripsi rahasia GoBiz: {}", e))?;

    let mut combined = Vec::with_capacity(12 + ciphertext.len());
    combined.extend_from_slice(&nonce_bytes);
    combined.extend_from_slice(&ciphertext);
    Ok(format!("v1:{}", BASE64.encode(combined)))
}

/// Mendekripsi rahasia GoBiz yang tersimpan di database.
pub fn decrypt_secret(encoded: &str, key_material: &str) -> Result<String, String> {
    let payload = encoded.strip_prefix("v1:").unwrap_or(encoded);
    let combined = BASE64
        .decode(payload)
        .map_err(|e| format!("Format ciphertext GoBiz tidak valid: {}", e))?;
    if combined.len() <= 12 {
        return Err("Ciphertext GoBiz korup atau terlalu pendek.".to_string());
    }

    let (nonce_bytes, ciphertext) = combined.split_at(12);
    let key = derive_aes_key(key_material);
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| format!("Gagal menginisialisasi cipher dekripsi: {}", e))?;
    let plaintext_bytes = cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| "Gagal mendekripsi token GoBiz (kunci enkripsi berubah atau data korup).".to_string())?;

    String::from_utf8(plaintext_bytes)
        .map_err(|e| format!("Hasil dekripsi token bukan UTF-8 valid: {}", e))
}

/// Menyamarkan nomor HP GoBiz untuk ditampilkan di UI (contoh: +62 812****789).
pub fn mask_phone(normalized_phone: &str) -> String {
    let digits: String = normalized_phone
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if digits.len() < 6 {
        return format!("+62 {}", digits);
    }
    let prefix = &digits[..3];
    let suffix = &digits[digits.len() - 3..];
    format!("+62 {}****{}", prefix, suffix)
}

/// Mengambil nama merchant (Tag '59') dari string QRIS EMVCo bila tersedia.
pub fn extract_merchant_name(qris: &str) -> Option<String> {
    if !qris.is_ascii() {
        return None;
    }
    let bytes = qris.as_bytes();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        let tag = &qris[i..i + 2];
        let len_str = &qris[i + 2..i + 4];
        let Ok(len) = len_str.parse::<usize>() else {
            break;
        };
        let end = i + 4 + len;
        if end > bytes.len() {
            break;
        }
        if tag == "59" {
            let name = qris[i + 4..end].trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        i = end;
    }
    None
}

fn try_decode_qris_luma(luma: &image::GrayImage) -> Option<String> {
    let (w, h) = luma.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(
        w as usize,
        h as usize,
        |x, y| luma.get_pixel(x as u32, y as u32)[0],
    );
    let grids = prepared.detect_grids();
    for grid in grids {
        if let Ok((_meta, content)) = grid.decode() {
            if let Ok(valid) = validate_static_qris(&content) {
                return Some(valid);
            }
        }
    }
    None
}

/// Membaca dan memvalidasi payload EMVCo QRIS dari byte gambar PNG/JPG/WebP/BMP/GIF.
/// Mendukung poster QRIS GoPay Merchant (mencoba gambar asli, resize, dan crop area tengah).
pub fn decode_qris_from_image_bytes(bytes: &[u8]) -> Result<String, String> {
    const MAX_IMAGE_BYTES: usize = 6 * 1024 * 1024;
    const MAX_DIMENSION: u32 = 6000;

    if bytes.is_empty() {
        return Err("File gambar QRIS kosong.".to_string());
    }
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("Ukuran gambar terlalu besar (maksimal 6 MB).".to_string());
    }

    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "Format gambar tidak dikenali. Gunakan PNG, JPG, atau WebP.".to_string())?;
    let (w, h) = reader
        .into_dimensions()
        .map_err(|_| "Gambar tidak valid atau rusak. Gunakan file PNG/JPG asli.".to_string())?;
    if w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION {
        return Err(format!(
            "Dimensi gambar tidak didukung ({}x{}). Maksimal {}x{} piksel.",
            w, h, MAX_DIMENSION, MAX_DIMENSION
        ));
    }

    let dyn_img = image::load_from_memory(bytes)
        .map_err(|_| "Gagal membaca gambar QRIS. Pastikan file PNG/JPG valid.".to_string())?;
    let luma = dyn_img.to_luma8();

    // 1. Coba decode langsung pada resolusi asli
    if let Some(valid) = try_decode_qris_luma(&luma) {
        return Ok(valid);
    }

    // 2. Jika gambar terlalu besar/kecil, coba resize ke skala optimal ~1000px
    if w > 1200 || h > 1200 {
        let resized = dyn_img
            .resize(1000, 1000, image::imageops::FilterType::Triangle)
            .to_luma8();
        if let Some(valid) = try_decode_qris_luma(&resized) {
            return Ok(valid);
        }
    } else if w < 400 || h < 400 {
        let upscaled = dyn_img
            .resize(800, 800, image::imageops::FilterType::Nearest)
            .to_luma8();
        if let Some(valid) = try_decode_qris_luma(&upscaled) {
            return Ok(valid);
        }
    }

    // 3. Coba crop area tengah (isolasi kotak QR pada poster QRIS GoPay Merchant / e-wallet)
    if h > w {
        let crop_y = (h as f32 * 0.15) as u32;
        let crop_h = (h as f32 * 0.70) as u32;
        if crop_h > 64 && crop_y + crop_h <= h {
            let cropped = image::imageops::crop_imm(&luma, 0, crop_y, w, crop_h).to_image();
            if let Some(valid) = try_decode_qris_luma(&cropped) {
                return Ok(valid);
            }
            if cropped.width() > 1000 || cropped.height() > 1000 {
                let cropped_resized = image::DynamicImage::ImageLuma8(cropped)
                    .resize(900, 900, image::imageops::FilterType::Triangle)
                    .to_luma8();
                if let Some(valid) = try_decode_qris_luma(&cropped_resized) {
                    return Ok(valid);
                }
            }
        }
    }

    Err("Kode QRIS valid tidak ditemukan pada gambar. Pastikan gambar QR jelas, tidak terpotong, dan berasal dari QRIS resmi.".to_string())
}

/// Membuat pratinjau ringkas string QRIS statis untuk ditampilkan di pengaturan (UTF-8 safe).
pub fn preview_qris(raw: &str) -> String {
    let trimmed = raw.trim();
    let char_count = trimmed.chars().count();
    if char_count <= 30 {
        return trimmed.to_string();
    }
    let prefix: String = trimmed.chars().take(18).collect();
    let suffix: String = trimmed
        .chars()
        .skip(char_count.saturating_sub(8))
        .collect();
    format!("{}...{}", prefix, suffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_static_qris() -> String {
        let body = "00020101021126610014COM.GO-JEK.WWW01189360091431234567890210G1234567890303UMI51440014ID.CO.QRIS.WWW0215ID10200123456780303UMI5204581253033605802ID5912WARUNG MAJU6007JAKARTA6105123456304";
        format!("{}{}", body, crc16_ccitt(body.as_bytes()))
    }

    #[test]
    fn crc16_ccitt_matches_emvco_standard_vector() {
        // Standar vektor CRC-16/CCITT-FALSE: "123456789" -> 0x29B1
        assert_eq!(crc16_ccitt(b"123456789"), "29B1");
    }

    #[test]
    fn build_dynamic_qris_inserts_amount_tag_and_recomputes_crc() {
        let static_qris = sample_static_qris();
        let dynamic = build_dynamic_qris(&static_qris, 25037).expect("harus valid");

        assert!(dynamic.starts_with("000201010212"), "harus berubah ke dinamis 010212");
        assert!(dynamic.contains("5405250375802ID"), "harus menyisipkan tag 54 panjang 05 nominal 25037");

        let (payload, crc) = dynamic.split_at(dynamic.len() - 4);
        assert_eq!(crc, crc16_ccitt(payload.as_bytes()));
    }

    #[test]
    fn decode_qris_from_image_bytes_decodes_png_and_extracts_merchant_name() {
        let body = "00020101021126610014COM.GO-JEK.WWW01189360091431234567890210G1234567890303UMI51440014ID.CO.QRIS.WWW0215ID10200123456780303UMI5204581253033605802ID5911WARUNG MAJU6007JAKARTA6105123456304";
        let static_qris = format!("{}{}", body, crc16_ccitt(body.as_bytes()));
        assert_eq!(extract_merchant_name(&static_qris).as_deref(), Some("WARUNG MAJU"));

        let code = qrcode::QrCode::new(static_qris.as_bytes()).expect("generate qr");
        let quiet = 4u32;
        let scale = 6u32;
        let modules = code.width() as u32;
        let dim = (modules + quiet * 2) * scale;
        let mut img = image::GrayImage::from_pixel(dim, dim, image::Luma([255u8]));
        for y in 0..modules {
            for x in 0..modules {
                if code[(x as usize, y as usize)] == qrcode::Color::Dark {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            img.put_pixel(
                                (x + quiet) * scale + dx,
                                (y + quiet) * scale + dy,
                                image::Luma([0u8]),
                            );
                        }
                    }
                }
            }
        }

        let mut png_bytes = Vec::new();
        image::DynamicImage::ImageLuma8(img)
            .write_to(&mut std::io::Cursor::new(&mut png_bytes), image::ImageFormat::Png)
            .expect("encode png");

        let decoded = decode_qris_from_image_bytes(&png_bytes).expect("decode qr png");
        assert_eq!(decoded, static_qris);

        assert!(decode_qris_from_image_bytes(b"not-an-image").is_err());
    }

    #[test]
    fn validate_static_qris_rejects_corrupted_crc_and_invalid_header() {
        let mut bad_crc = sample_static_qris();
        let last = bad_crc.pop().unwrap();
        bad_crc.push(if last == '0' { '1' } else { '0' });
        assert!(validate_static_qris(&bad_crc).is_err());

        assert!(validate_static_qris("BUKAN_QRIS_VALID_123456789012345678901234567890").is_err());
        assert!(build_dynamic_qris(&sample_static_qris(), 0).is_err());
    }

    #[test]
    fn secret_encryption_roundtrip_works_and_fails_with_wrong_key() {
        let secret = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.test-token";
        let enc = encrypt_secret(secret, "super-secret-key").expect("enkripsi sukses");
        assert!(enc.starts_with("v1:"));
        assert_ne!(enc, secret);

        let dec = decrypt_secret(&enc, "super-secret-key").expect("dekripsi sukses");
        assert_eq!(dec, secret);

        assert!(decrypt_secret(&enc, "wrong-key").is_err());
    }

    #[test]
    fn mask_phone_hides_middle_digits() {
        assert_eq!(mask_phone("81234567890"), "+62 812****890");
    }

    #[test]
    fn utf8_qris_does_not_panic_and_existing_tag_54_is_replaced_cleanly() {
        let bad_utf8 = format!(
            "000201010211{}5802ID{}6304😀",
            "A".repeat(20),
            "B".repeat(10)
        );
        assert!(validate_static_qris(&bad_utf8).is_err());
        assert!(!preview_qris("000201010211🔥🚀🔥🚀🔥🚀🔥🚀🔥🚀🔥🚀🔥🚀🔥🚀").is_empty());

        let body_with_54 = "0002010102115204581253033605405100005802ID5904TOKO6007JAKARTA6304";
        let qris_with_54 = format!("{}{}", body_with_54, crc16_ccitt(body_with_54.as_bytes()));
        let dynamic = build_dynamic_qris(&qris_with_54, 25037).expect("harus valid");
        assert!(!dynamic.contains("540510000"), "tag 54 lama wajib dihapus");
        assert_eq!(dynamic.matches("540525037").count(), 1);
        let (payload, crc) = dynamic.split_at(dynamic.len() - 4);
        assert_eq!(crc, crc16_ccitt(payload.as_bytes()));
    }
}
