use chrono::{DateTime, Duration, Utc};
use rand::RngCore;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::process::Command;

const BASE_URL: &str = "https://api.gobiz.co.id";
const ANALYTICS_URL: &str = "https://api.gojekapi.com/merchant-analytics/v2/merchants/transactions";
const CLIENT_ID: &str = "go-biz-web-new";

#[derive(Debug)]
pub enum GoBizError {
    Unauthorized(String),
    Upstream(String),
    InvalidInput(String),
}

impl std::fmt::Display for GoBizError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GoBizError::Unauthorized(m) => write!(f, "GoBiz Unauthorized: {}", m),
            GoBizError::Upstream(m) => write!(f, "GoBiz Error: {}", m),
            GoBizError::InvalidInput(m) => write!(f, "{}", m),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtpRequestResult {
    pub otp_token: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoBizTokenSet {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoBizMerchantInfo {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoBizTransaction {
    pub tx_id: String,
    pub amount_rupiah: Decimal,
    pub transaction_time: Option<DateTime<Utc>>,
    pub status: String,
    pub payment_type: String,
}

/// Normalisasi nomor HP Indonesia menjadi digit tanpa awalan 0/+62/62 (contoh: 08123456789 -> 8123456789).
pub fn normalize_phone_id(raw: &str) -> Result<String, String> {
    let digits: String = raw.trim().chars().filter(|c| c.is_ascii_digit()).collect();
    let stripped = if let Some(rest) = digits.strip_prefix("62") {
        rest.to_string()
    } else if let Some(rest) = digits.strip_prefix('0') {
        rest.to_string()
    } else {
        digits
    };

    if !stripped.starts_with('8') || stripped.len() < 8 || stripped.len() > 14 {
        return Err(
            "Nomor HP GoBiz tidak valid. Gunakan format Indonesia (contoh: 08123456789 atau +628123456789)."
                .to_string(),
        );
    }

    Ok(stripped)
}

pub fn generate_uuid_v4() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

fn auth_headers(unique_id: &str, access_token: Option<&str>) -> Vec<(&'static str, String)> {
    let auth_val = match access_token {
        Some(t) if !t.is_empty() => format!("Bearer {}", t),
        _ => "Bearer".to_string(),
    };
    vec![
        ("Accept", "application/json, text/plain, */*".to_string()),
        ("Accept-Language", "id".to_string()),
        ("Authentication-Type", "go-id".to_string()),
        ("Authorization", auth_val),
        ("Connection", "keep-alive".to_string()),
        ("Content-Type", "application/json".to_string()),
        ("Gojek-Country-Code", "ID".to_string()),
        ("Gojek-Timezone", "Asia/Jakarta".to_string()),
        ("Origin", "https://portal.gofoodmerchant.co.id".to_string()),
        ("Referer", "https://portal.gofoodmerchant.co.id/".to_string()),
        ("Sec-Fetch-Dest", "empty".to_string()),
        ("Sec-Fetch-Mode", "cors".to_string()),
        ("Sec-Fetch-Site", "cross-site".to_string()),
        (
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Safari/537.36".to_string(),
        ),
        ("X-AppVersion", "platform-v3.107.0-94ce5d57".to_string()),
        ("X-PhoneMake", "Windows 10 64-bit".to_string()),
        ("X-PhoneModel", "Chrome 149.0.0.0 on Windows 10 64-bit".to_string()),
        ("X-Platform", "Web".to_string()),
        ("X-User-Locale", "en-US".to_string()),
        ("X-User-Type", "merchant".to_string()),
        ("sec-ch-ua", "\"Google Chrome\";v=\"149\", \"Chromium\";v=\"149\", \"Not)A;Brand\";v=\"24\"".to_string()),
        ("sec-ch-ua-mobile", "?0".to_string()),
        ("sec-ch-ua-platform", "\"Windows\"".to_string()),
        ("x-DeviceOS", "Web".to_string()),
        ("x-appId", "go-biz-web-dashboard".to_string()),
        ("x-uniqueid", unique_id.to_string()),
    ]
}

fn extract_gobiz_error(val: &Value) -> Option<String> {
    val.get("errors")
        .and_then(|e| e.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| {
            first
                .get("message")
                .or_else(|| first.get("message_title"))
                .or_else(|| first.get("code"))
                .and_then(|v| v.as_str())
        })
        .map(|s| s.to_string())
}

fn escape_curl_cfg_value(s: &str) -> Result<String, GoBizError> {
    if s.chars().any(|c| c.is_control()) {
        return Err(GoBizError::InvalidInput(
            "Input mengandung karakter kontrol yang tidak diizinkan.".to_string(),
        ));
    }
    Ok(s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn build_curl_config(
    url: &str,
    headers: &[(&str, String)],
    body_str: &str,
) -> Result<String, GoBizError> {
    let mut cfg = String::new();
    cfg.push_str(&format!("url = \"{}\"\n", escape_curl_cfg_value(url)?));
    for (k, v) in headers {
        cfg.push_str(&format!(
            "header = \"{}: {}\"\n",
            escape_curl_cfg_value(k)?,
            escape_curl_cfg_value(v)?
        ));
    }
    cfg.push_str(&format!(
        "data-raw = \"{}\"\n",
        escape_curl_cfg_value(body_str)?
    ));
    Ok(cfg)
}

fn parse_curl_output(raw: &str) -> Result<(u16, Value), GoBizError> {
    let Some((json_part, status_part)) = raw.rsplit_once('\n') else {
        return Err(GoBizError::Upstream(
            "Respons layanan GoBiz tidak lengkap atau tidak valid.".to_string(),
        ));
    };
    let status_code = status_part
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&code| (100..=599).contains(&code))
        .ok_or_else(|| {
            GoBizError::Upstream("Kode status HTTP dari layanan GoBiz tidak valid.".to_string())
        })?;
    let parsed: Value = serde_json::from_str(json_part.trim()).unwrap_or_else(|_| {
        json!({
            "raw_body": json_part.trim()
        })
    });
    Ok((status_code, parsed))
}

/// Menjalankan POST JSON via `curl -4` secara non-blocking.
/// Header & body sensitif dikirim melalui stdin (`--config -`) agar tidak terlihat di `/proc/<pid>/cmdline`.
async fn curl_post_json(
    url: &str,
    headers: &[(&str, String)],
    body: &Value,
) -> Result<(u16, Value), GoBizError> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;

    let body_str = serde_json::to_string(body)
        .map_err(|e| GoBizError::Upstream(format!("Gagal serialisasi JSON: {}", e)))?;

    let cfg = build_curl_config(url, headers, &body_str)?;

    let mut child = Command::new("curl")
        .arg("-4")
        .arg("-sS")
        .arg("--max-time")
        .arg("20")
        .arg("-X")
        .arg("POST")
        .arg("-K")
        .arg("-")
        .arg("-w")
        .arg("\n%{http_code}")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            tracing::error!("Gagal menjalankan proses curl GoBiz: {}", e);
            GoBizError::Upstream("Layanan autentikasi GoBiz sementara tidak tersedia.".to_string())
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(cfg.as_bytes()).await;
        let _ = stdin.shutdown().await;
    }

    let output = child.wait_with_output().await.map_err(|e| {
        tracing::error!("Gagal menunggu respons curl GoBiz: {}", e);
        GoBizError::Upstream("Layanan autentikasi GoBiz sementara tidak tersedia.".to_string())
    })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        tracing::warn!("Permintaan curl GoBiz gagal (stderr): {}", stderr.trim());
        return Err(GoBizError::Upstream(
            "Gagal terhubung ke layanan GoBiz. Silakan coba lagi.".to_string(),
        ));
    }

    let raw = String::from_utf8_lossy(&output.stdout);
    parse_curl_output(&raw)
}

/// Step 1 login OTP: mengirim kode OTP SMS ke nomor HP GoBiz merchant.
pub async fn request_otp(
    phone_normalized: &str,
    mock_mode: bool,
) -> Result<OtpRequestResult, GoBizError> {
    if mock_mode {
        return Ok(OtpRequestResult {
            otp_token: Some(format!("mock-otp-token-{}", phone_normalized)),
            message: "[MOCK MODE] OTP simulasi berhasil dikirim. Masukkan kode OTP apa saja (contoh: 1234).".to_string(),
        });
    }

    let unique_id = generate_uuid_v4();
    let headers = auth_headers(&unique_id, None);
    let payload = json!({
        "client_id": CLIENT_ID,
        "phone_number": phone_normalized,
        "country_code": "62",
        "login_type": "otp"
    });

    let (status, req_data) =
        curl_post_json(&format!("{}/goid/login/request", BASE_URL), &headers, &payload).await?;

    if let Some(err_msg) = extract_gobiz_error(&req_data) {
        return Err(GoBizError::Upstream(format!("Request OTP gagal: {}", err_msg)));
    }
    if status >= 400 {
        return Err(GoBizError::Upstream(format!(
            "Request OTP ditolak GoBiz (HTTP {})",
            status
        )));
    }

    let data_node = req_data.get("data").unwrap_or(&req_data);
    let otp_token = data_node
        .get("otp_token")
        .or_else(|| data_node.get("token"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    let channel_hint = data_node
        .get("otp_type")
        .or_else(|| data_node.get("channel"))
        .or_else(|| data_node.get("delivery_method"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let message = match channel_hint {
        Some(ch) => format!(
            "Kode OTP telah dikirim oleh GoBiz melalui {} (cek SMS / WhatsApp / Email terdaftar).",
            ch.to_uppercase()
        ),
        None => "Kode OTP telah dikirim oleh GoBiz. Cek SMS, WhatsApp (Gojek/GoBiz), atau Email terdaftar."
            .to_string(),
    };

    Ok(OtpRequestResult { otp_token, message })
}

/// Step 2 login OTP: menukar kode OTP SMS menjadi access_token & refresh_token GoBiz.
pub async fn verify_otp(
    phone_normalized: &str,
    otp_code: &str,
    otp_token: Option<&str>,
    mock_mode: bool,
) -> Result<GoBizTokenSet, GoBizError> {
    let trimmed_otp = otp_code.trim();
    if trimmed_otp.is_empty() || trimmed_otp.len() > 12 {
        return Err(GoBizError::InvalidInput(
            "Kode OTP tidak valid atau kosong.".to_string(),
        ));
    }

    if mock_mode {
        return Ok(GoBizTokenSet {
            access_token: format!("mock-access-token-{}", phone_normalized),
            refresh_token: Some(format!("mock-refresh-token-{}", phone_normalized)),
            expires_in: Some(86400),
        });
    }

    let unique_id = generate_uuid_v4();
    let headers = auth_headers(&unique_id, None);

    let data_field = if let Some(tok) = otp_token.filter(|t| !t.is_empty()) {
        json!({
            "otp": trimmed_otp,
            "otp_token": tok
        })
    } else {
        json!({
            "otp": trimmed_otp,
            "phone_number": phone_normalized
        })
    };

    let payload = json!({
        "client_id": CLIENT_ID,
        "grant_type": "otp",
        "data": data_field
    });

    let (status, token_data) =
        curl_post_json(&format!("{}/goid/token", BASE_URL), &headers, &payload).await?;

    if let Some(err_msg) = extract_gobiz_error(&token_data) {
        return Err(GoBizError::Unauthorized(format!(
            "Verifikasi OTP gagal: {}",
            err_msg
        )));
    }
    if status == 401 || status == 403 {
        return Err(GoBizError::Unauthorized(
            "Kode OTP salah atau sudah kedaluwarsa.".to_string(),
        ));
    }
    if status >= 400 {
        return Err(GoBizError::Upstream(format!(
            "Verifikasi OTP ditolak GoBiz (HTTP {})",
            status
        )));
    }

    let access_token = token_data
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GoBizError::Upstream("Respons GoBiz tidak menyertakan access_token.".to_string())
        })?
        .to_string();

    let refresh_token = token_data
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let expires_in = token_data.get("expires_in").and_then(|v| v.as_i64());

    Ok(GoBizTokenSet {
        access_token,
        refresh_token,
        expires_in,
    })
}

/// Login GoBiz menggunakan Email & Password (jalur portal.gofoodmerchant.co.id).
/// Password tidak pernah dicatat di log maupun disimpan di database.
pub async fn login_with_email(
    email: &str,
    password: &str,
    mock_mode: bool,
) -> Result<GoBizTokenSet, GoBizError> {
    let trimmed_email = email.trim().to_lowercase();
    if trimmed_email.is_empty()
        || trimmed_email.len() > 150
        || !trimmed_email.contains('@')
        || !trimmed_email.contains('.')
    {
        return Err(GoBizError::InvalidInput(
            "Format email GoBiz tidak valid.".to_string(),
        ));
    }
    if password.is_empty() {
        return Err(GoBizError::InvalidInput(
            "Password GoBiz wajib diisi.".to_string(),
        ));
    }

    if mock_mode {
        return Ok(GoBizTokenSet {
            access_token: format!("mock-email-access-token-{}", trimmed_email),
            refresh_token: Some(format!("mock-email-refresh-token-{}", trimmed_email)),
            expires_in: Some(86400),
        });
    }

    let unique_id = generate_uuid_v4();
    let headers = auth_headers(&unique_id, None);

    // Step 1: Inisiasi login email ke GoID
    let req_payload = json!({
        "email": trimmed_email,
        "login_type": "password",
        "client_id": CLIENT_ID
    });
    let (req_status, req_data) =
        curl_post_json(&format!("{}/goid/login/request", BASE_URL), &headers, &req_payload).await?;

    if let Some(err_msg) = extract_gobiz_error(&req_data) {
        return Err(if req_status == 401 || req_status == 403 {
            GoBizError::Unauthorized(format!("Login email GoBiz ditolak: {}", err_msg))
        } else {
            GoBizError::Upstream(format!("Permintaan login GoBiz gagal: {}", err_msg))
        });
    }
    if req_status == 401 || req_status == 403 {
        return Err(GoBizError::Unauthorized(
            "Email tidak terdaftar atau tidak diizinkan login ke GoBiz.".to_string(),
        ));
    }
    if req_status >= 400 {
        return Err(GoBizError::Upstream(format!(
            "Permintaan login GoBiz ditolak (HTTP {})",
            req_status
        )));
    }

    // Step 2: Tukar email + password menjadi access_token & refresh_token
    let token_payload = json!({
        "client_id": CLIENT_ID,
        "grant_type": "password",
        "data": {
            "email": trimmed_email,
            "password": password,
            "user_type": "merchant"
        }
    });
    let (status, token_data) =
        curl_post_json(&format!("{}/goid/token", BASE_URL), &headers, &token_payload).await?;

    if let Some(err_msg) = extract_gobiz_error(&token_data) {
        return Err(if status == 400 || status == 401 || status == 403 {
            GoBizError::Unauthorized(format!("Login GoBiz gagal: {}", err_msg))
        } else {
            GoBizError::Upstream(format!("Login GoBiz gagal: {}", err_msg))
        });
    }
    if status == 401 || status == 403 {
        return Err(GoBizError::Unauthorized(
            "Email atau password GoBiz salah.".to_string(),
        ));
    }
    if status >= 400 {
        return Err(GoBizError::Upstream(format!(
            "Login GoBiz ditolak (HTTP {})",
            status
        )));
    }

    let access_token = token_data
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            GoBizError::Upstream("Respons GoBiz tidak menyertakan access_token.".to_string())
        })?
        .to_string();

    let refresh_token = token_data
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());

    let expires_in = token_data.get("expires_in").and_then(|v| v.as_i64());

    Ok(GoBizTokenSet {
        access_token,
        refresh_token,
        expires_in,
    })
}

/// Mencoba memperbarui access_token memakai refresh_token saat menerima 401.
pub async fn refresh_access_token(
    refresh_token: &str,
    mock_mode: bool,
) -> Result<GoBizTokenSet, GoBizError> {
    if mock_mode {
        return Ok(GoBizTokenSet {
            access_token: format!("mock-refreshed-{}", generate_uuid_v4()),
            refresh_token: Some(refresh_token.to_string()),
            expires_in: Some(86400),
        });
    }

    let unique_id = generate_uuid_v4();
    let headers = auth_headers(&unique_id, None);
    let payload = json!({
        "client_id": CLIENT_ID,
        "grant_type": "refresh_token",
        "data": {
            "refresh_token": refresh_token
        }
    });

    let (status, token_data) =
        curl_post_json(&format!("{}/goid/token", BASE_URL), &headers, &payload).await?;

    if status == 401 || status == 403 || extract_gobiz_error(&token_data).is_some() {
        return Err(GoBizError::Unauthorized(
            extract_gobiz_error(&token_data)
                .unwrap_or_else(|| "Refresh token GoBiz kedaluwarsa.".to_string()),
        ));
    }

    let access_token = token_data
        .get("access_token")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GoBizError::Unauthorized("Refresh token tidak mengembalikan access_token.".to_string()))?
        .to_string();

    Ok(GoBizTokenSet {
        access_token,
        refresh_token: token_data
            .get("refresh_token")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .or_else(|| Some(refresh_token.to_string())),
        expires_in: token_data.get("expires_in").and_then(|v| v.as_i64()),
    })
}

/// Mengambil daftar merchant yang terasosiasi dengan akun GoBiz (`POST /v1/merchants/search`).
pub async fn fetch_merchants(
    http: &reqwest::Client,
    access_token: &str,
    mock_mode: bool,
) -> Result<Vec<GoBizMerchantInfo>, GoBizError> {
    if mock_mode {
        return Ok(vec![GoBizMerchantInfo {
            id: "M-MOCK-001".to_string(),
            name: "GoPay Merchant (Mock Mode)".to_string(),
        }]);
    }

    let unique_id = generate_uuid_v4();
    let mut req = http.post(format!("{}/v1/merchants/search", BASE_URL));
    for (k, v) in auth_headers(&unique_id, Some(access_token)) {
        req = req.header(k, v);
    }

    let resp = req
        .json(&json!({
            "from": 0,
            "to": 50,
            "_source": ["id", "merchant_name"]
        }))
        .send()
        .await
        .map_err(|e| GoBizError::Upstream(format!("Gagal mengambil daftar merchant: {}", e)))?;

    let status = resp.status();
    let body: Value = resp
        .json()
        .await
        .map_err(|e| GoBizError::Upstream(format!("Gagal parsing JSON merchant: {}", e)))?;

    if status.as_u16() == 401 {
        return Err(GoBizError::Unauthorized(
            "Token GoBiz tidak valid atau telah kedaluwarsa.".to_string(),
        ));
    }
    if !status.is_success() {
        return Err(GoBizError::Upstream(
            extract_gobiz_error(&body)
                .unwrap_or_else(|| format!("Gagal mengambil merchant (HTTP {})", status.as_u16())),
        ));
    }

    let list = parse_merchant_list(&body);
    if list.is_empty() {
        return Err(GoBizError::Upstream(
            "Tidak ada merchant GoBiz yang terasosiasi dengan akun ini.".to_string(),
        ));
    }
    Ok(list)
}

pub fn parse_merchant_list(body: &Value) -> Vec<GoBizMerchantInfo> {
    let candidates: Vec<&Value> = if let Some(arr) = body.as_array() {
        arr.iter().collect()
    } else if let Some(arr) = body.get("merchants").and_then(|v| v.as_array()) {
        arr.iter().collect()
    } else if let Some(arr) = body.get("hits").and_then(|v| v.as_array()) {
        arr.iter().collect()
    } else if let Some(arr) = body
        .get("hits")
        .and_then(|v| v.get("hits"))
        .and_then(|v| v.as_array())
    {
        arr.iter()
            .map(|h| h.get("_source").unwrap_or(h))
            .collect()
    } else if let Some(arr) = body.get("data").and_then(|v| v.as_array()) {
        arr.iter().collect()
    } else {
        Vec::new()
    };

    candidates
        .into_iter()
        .filter_map(|item| {
            let id = item
                .get("id")
                .or_else(|| item.get("merchant_id"))
                .and_then(|v| v.as_str())?
                .trim()
                .to_string();
            if id.is_empty() {
                return None;
            }
            let name = item
                .get("merchant_name")
                .or_else(|| item.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("GoPay Merchant")
                .trim()
                .to_string();
            Some(GoBizMerchantInfo { id, name })
        })
        .collect()
}

fn parse_gross_amount_rupiah(raw_amount: Option<&Value>) -> Option<Decimal> {
    let val = raw_amount?;
    if let Some(n) = val.as_i64() {
        return Some(Decimal::new(n, 2)); // gross_amount dalam satuan sen (100 = Rp 1)
    }
    if let Some(f) = val.as_f64() {
        let cents = f.round() as i64;
        return Some(Decimal::new(cents, 2));
    }
    if let Some(s) = val.as_str() {
        if let Ok(n) = s.trim().parse::<i64>() {
            return Some(Decimal::new(n, 2));
        }
        if let Ok(d) = s.trim().parse::<Decimal>() {
            return Some(d);
        }
    }
    None
}

fn parse_rfc3339_utc(raw: Option<&Value>) -> Option<DateTime<Utc>> {
    let s = raw?.as_str()?;
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

pub fn parse_analytics_transactions(body: &Value) -> Vec<GoBizTransaction> {
    let Some(arr) = body.get("transactions").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|tx| {
            let amount = parse_gross_amount_rupiah(tx.get("gross_amount"))?;
            let tx_id = tx
                .get("transaction_id")
                .or_else(|| tx.get("id"))
                .or_else(|| tx.get("order_id"))
                .and_then(|v| v.as_str())?
                .trim()
                .to_string();
            if tx_id.is_empty() {
                return None;
            }
            let status = tx
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("SETTLEMENT")
                .to_uppercase();
            let payment_type = tx
                .get("payment_type")
                .and_then(|v| v.as_str())
                .unwrap_or("QRIS")
                .to_uppercase();
            Some(GoBizTransaction {
                tx_id,
                amount_rupiah: amount,
                transaction_time: parse_rfc3339_utc(tx.get("transaction_time")),
                status,
                payment_type,
            })
        })
        .collect()
}

pub fn parse_journal_transactions(body: &Value) -> Vec<GoBizTransaction> {
    let Some(arr) = body.get("data").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let tx = item.get("metadata").and_then(|m| m.get("transaction"))?;
            let amount = parse_gross_amount_rupiah(tx.get("gross_amount"))?;
            let tx_id = tx
                .get("transaction_id")
                .or_else(|| tx.get("order_id"))
                .or_else(|| item.get("id"))
                .and_then(|v| v.as_str())?
                .trim()
                .to_string();
            if tx_id.is_empty() {
                return None;
            }
            let status = tx
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("SETTLEMENT")
                .to_uppercase();
            let payment_type = tx
                .get("payment_type")
                .and_then(|v| v.as_str())
                .unwrap_or("QRIS")
                .to_uppercase();
            Some(GoBizTransaction {
                tx_id,
                amount_rupiah: amount,
                transaction_time: parse_rfc3339_utc(tx.get("transaction_time")),
                status,
                payment_type,
            })
        })
        .collect()
}

/// Mengambil mutasi transaksi terbaru dari Analytics API dengan fallback otomatis ke Journal API.
pub async fn fetch_recent_transactions(
    http: &reqwest::Client,
    access_token: &str,
    merchant_id: &str,
    days: i64,
    size: usize,
) -> Result<Vec<GoBizTransaction>, GoBizError> {
    let now = Utc::now();
    let start_time = (now - Duration::days(days.max(1))).to_rfc3339();
    let end_time = now.to_rfc3339();

    // 1. Coba Analytics API
    let analytics_res = http
        .get(ANALYTICS_URL)
        .query(&[
            ("from", "0"),
            ("size", &size.to_string()),
            ("statuses", "SETTLEMENT,CAPTURE"),
            (
                "payment_types",
                "QRIS,GOPAY,OFFLINE_CREDIT_CARD,OFFLINE_DEBIT_CARD,CREDIT_CARD",
            ),
            ("start_time", start_time.as_str()),
            ("end_time", end_time.as_str()),
            ("merchant_ids", merchant_id),
        ])
        .header("accept", "application/json, text/plain, */*")
        .header("accept-language", "id-ID,id;q=0.9,en-US;q=0.8,en;q=0.7")
        .header("authentication-type", "go-id")
        .header("authorization", format!("Bearer {}", access_token))
        .header("content-type", "application/json")
        .send()
        .await;

    match analytics_res {
        Ok(resp) => {
            if resp.status().as_u16() == 401 {
                return Err(GoBizError::Unauthorized(
                    "Token GoBiz kedaluwarsa saat mengambil Analytics.".to_string(),
                ));
            }
            if resp.status().is_success() {
                if let Ok(body) = resp.json::<Value>().await {
                    let txs = parse_analytics_transactions(&body);
                    if !txs.is_empty() {
                        return Ok(txs);
                    }
                }
            }
        }
        Err(err) => {
            tracing::warn!("GoBiz Analytics API gagal ({}), beralih ke Journal API.", err);
        }
    }

    // 2. Fallback ke Journal API (sesuai `gobiz.js`)
    let journal_body = json!({
        "from": 0,
        "size": size,
        "sort": { "time": { "order": "desc" } },
        "included_categories": { "incoming": ["transaction_share", "action"] },
        "query": [{
            "op": "and",
            "clauses": [
                {
                    "op": "not",
                    "clauses": [{
                        "op": "or",
                        "clauses": [
                            { "field": "metadata.source", "op": "in", "value": ["GOSAVE_ONLINE", "GoSave", "GODEALS_ONLINE"] },
                            { "field": "metadata.gopay.source", "op": "in", "value": ["GOSAVE_ONLINE", "GoSave", "GODEALS_ONLINE"] }
                        ]
                    }]
                },
                {
                    "field": "metadata.transaction.status",
                    "op": "in",
                    "value": ["settlement", "capture"]
                },
                {
                    "op": "or",
                    "clauses": [{
                        "op": "or",
                        "clauses": [{
                            "field": "metadata.transaction.payment_type",
                            "op": "in",
                            "value": ["qris", "gopay", "offline_credit_card", "offline_debit_card", "credit_card"]
                        }]
                    }]
                },
                { "field": "metadata.transaction.transaction_time", "op": "gte", "value": start_time },
                { "field": "metadata.transaction.transaction_time", "op": "lte", "value": end_time },
                { "field": "metadata.transaction.merchant_id", "op": "equal", "value": merchant_id }
            ]
        }]
    });

    let journal_resp = http
        .post(format!("{}/journals/search", BASE_URL))
        .header(
            "accept",
            "application/json, text/plain, */*, application/vnd.journal.v1+json",
        )
        .header("accept-language", "id-ID,id;q=0.9,en-US;q=0.8,en;q=0.7")
        .header("authentication-type", "go-id")
        .header("authorization", format!("Bearer {}", access_token))
        .header("content-type", "application/json")
        .json(&journal_body)
        .send()
        .await
        .map_err(|e| GoBizError::Upstream(format!("Gagal mengambil Journal GoBiz: {}", e)))?;

    if journal_resp.status().as_u16() == 401 {
        return Err(GoBizError::Unauthorized(
            "Token GoBiz kedaluwarsa saat mengambil Journal.".to_string(),
        ));
    }
    if !journal_resp.status().is_success() {
        return Err(GoBizError::Upstream(format!(
            "HTTP Error Journal GoBiz: {}",
            journal_resp.status().as_u16()
        )));
    }

    let body: Value = journal_resp
        .json()
        .await
        .map_err(|e| GoBizError::Upstream(format!("Gagal parsing JSON Journal GoBiz: {}", e)))?;

    Ok(parse_journal_transactions(&body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_phone_id_handles_common_formats() {
        assert_eq!(normalize_phone_id("08123456789").unwrap(), "8123456789");
        assert_eq!(normalize_phone_id("+62 812-3456-789").unwrap(), "8123456789");
        assert_eq!(normalize_phone_id("6281234567890").unwrap(), "81234567890");
        assert!(normalize_phone_id("12345").is_err());
        assert!(normalize_phone_id("0211234567").is_err());
    }

    #[test]
    fn parse_merchant_list_supports_multiple_gobiz_response_shapes() {
        let elastic_shape = json!({
            "hits": {
                "hits": [
                    { "_source": { "id": "M-123", "merchant_name": "Kopi Nusantara" } }
                ]
            }
        });
        let merchants = parse_merchant_list(&elastic_shape);
        assert_eq!(merchants.len(), 1);
        assert_eq!(merchants[0].id, "M-123");
        assert_eq!(merchants[0].name, "Kopi Nusantara");

        let direct_shape = json!({
            "merchants": [{ "merchant_id": "M-456", "name": "Toko Berkah" }]
        });
        let merchants2 = parse_merchant_list(&direct_shape);
        assert_eq!(merchants2[0].id, "M-456");
        assert_eq!(merchants2[0].name, "Toko Berkah");
    }

    #[test]
    fn parse_analytics_and_journal_transactions_extract_rupiah_amounts() {
        let analytics = json!({
            "transactions": [
                {
                    "transaction_id": "TX-001",
                    "gross_amount": 2503700,
                    "transaction_time": "2026-12-04T12:00:00Z",
                    "status": "SETTLEMENT",
                    "payment_type": "QRIS"
                }
            ]
        });
        let parsed = parse_analytics_transactions(&analytics);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].tx_id, "TX-001");
        assert_eq!(parsed[0].amount_rupiah, Decimal::new(2503700, 2));

        let journal = json!({
            "data": [
                {
                    "id": "JRN-002",
                    "metadata": {
                        "transaction": {
                            "order_id": "ORD-002",
                            "gross_amount": 1854200,
                            "transaction_time": "2026-12-04T12:05:00Z",
                            "status": "capture",
                            "payment_type": "qris"
                        }
                    }
                }
            ]
        });
        let parsed_j = parse_journal_transactions(&journal);
        assert_eq!(parsed_j.len(), 1);
        assert_eq!(parsed_j[0].tx_id, "ORD-002");
        assert_eq!(parsed_j[0].amount_rupiah, Decimal::new(1854200, 2));
        assert_eq!(parsed_j[0].status, "CAPTURE");
    }

    #[test]
    fn curl_config_blocks_control_chars_and_parser_rejects_corrupt_stdout() {
        let headers = vec![("Accept", "application/json".to_string())];
        assert!(build_curl_config("https://api.gobiz.co.id/x", &headers, "{\"a\":1}").is_ok());
        assert!(build_curl_config("https://api.gobiz.co.id/x\nurl=evil", &headers, "{}").is_err());
        assert!(build_curl_config(
            "https://api.gobiz.co.id/x",
            &[("X-Test", "val\0inject".to_string())],
            "{}"
        )
        .is_err());

        // Output kosong atau tanpa newline wajib error (tidak boleh fallback HTTP 200)
        assert!(parse_curl_output("").is_err());
        assert!(parse_curl_output("{\"ok\":true}").is_err());
        assert!(parse_curl_output("{\"ok\":true}\nnot_a_code").is_err());
        assert!(parse_curl_output("{\"ok\":true}\n000").is_err());

        let (code, body) = parse_curl_output("{\"access_token\":\"tok\"}\n200").unwrap();
        assert_eq!(code, 200);
        assert_eq!(body["access_token"], "tok");
    }
}
