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

    // Ubah Point of Initiation Method dari statis (010211) ke dinamis (010212)
    let step1 = if without_crc.contains("010211") {
        without_crc.replacen("010211", "010212", 1)
    } else {
        without_crc.to_string()
    };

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

/// Membuat pratinjau ringkas string QRIS statis untuk ditampilkan di pengaturan.
pub fn preview_qris(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 30 {
        return trimmed.to_string();
    }
    format!("{}...{}", &trimmed[..18], &trimmed[trimmed.len() - 8..])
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
}
