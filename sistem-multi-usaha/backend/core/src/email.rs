use lettre::message::header::ContentType;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use rand::Rng;
use serde_json::json;
use std::time::Duration;

pub(crate) const OTP_EMAIL_SUBJECT: &str = "Kode OTP Masuk Multi-Usaha";

pub(crate) fn sanitize_display_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '"' | '\\' | ',' | ';'))
        .take(80)
        .collect();
    cleaned.trim().to_string()
}

pub(crate) fn build_recipient_mailbox(
    recipient_name: &str,
    recipient_email: &str,
) -> Result<Mailbox, String> {
    let addr: Address = recipient_email
        .trim()
        .parse()
        .map_err(|e| format!("Alamat email penerima tidak valid: {}", e))?;
    let safe_name = sanitize_display_name(recipient_name);
    let name_opt = if safe_name.is_empty() {
        None
    } else {
        Some(safe_name)
    };
    Ok(Mailbox::new(name_opt, addr))
}

pub fn generate_dynamic_otp() -> String {
    let mut rng = rand::thread_rng();
    let code: u32 = rng.gen_range(100_000..=999_999);
    code.to_string()
}

pub async fn send_otp_email(
    recipient_email: &str,
    recipient_name: &str,
    otp_code: &str,
) -> Result<(), String> {
    let email_body = format!(
        r#"Halo {},

Kode One-Time Password (OTP) Anda untuk masuk ke Sistem Manajemen Multi-Usaha adalah:

    {}

Kode ini bersifat rahasia dan berlaku selama 5 menit.
Jangan berikan kode ini kepada siapa pun termasuk staf atau pihak yang mengaku sebagai admin.

Salam,
Tim Keamanan Multi-Usaha
"#,
        recipient_name, otp_code
    );

    // 1. Cek apakah ada RESEND_API_KEY
    let resend_api_key = std::env::var("RESEND_API_KEY").unwrap_or_default();
    if !resend_api_key.trim().is_empty() {
        let from_email = std::env::var("RESEND_FROM")
            .unwrap_or_else(|_| "MultiUsaha <onboarding@resend.dev>".to_string());
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("Gagal menginisialisasi HTTP client Resend: {}", e))?;
        let payload = json!({
            "from": from_email,
            "to": [recipient_email.trim()],
            "subject": OTP_EMAIL_SUBJECT,
            "text": email_body,
        });

        let res = client
            .post("https://api.resend.com/emails")
            .bearer_auth(resend_api_key.trim())
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Request Resend gagal: {}", e))?;

        if res.status().is_success() {
            tracing::info!(
                "✉️ [Resend API] Email OTP berhasil dikirim ke {}",
                recipient_email
            );
            return Ok(());
        } else {
            let err_text = res.text().await.unwrap_or_default();
            tracing::error!("❌ [Resend API] Gagal kirim email: {}", err_text);
            return Err(format!("Resend API error: {}", err_text));
        }
    }

    // 2. Fallback SMTP
    let smtp_host = std::env::var("SMTP_HOST").unwrap_or_default();
    let smtp_port: u16 = std::env::var("SMTP_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(587);
    let smtp_user = std::env::var("SMTP_USER").unwrap_or_default();
    let smtp_pass = std::env::var("SMTP_PASSWORD").unwrap_or_default();
    let smtp_from = std::env::var("SMTP_FROM")
        .unwrap_or_else(|_| "MultiUsaha <no-reply@multi-usaha.com>".to_string());

    if !smtp_host.trim().is_empty() && !smtp_user.trim().is_empty() {
        let to_mailbox = build_recipient_mailbox(recipient_name, recipient_email)?;
        let email = Message::builder()
            .from(
                smtp_from
                    .parse()
                    .map_err(|e| format!("Header FROM tidak valid: {}", e))?,
            )
            .to(to_mailbox)
            .subject(OTP_EMAIL_SUBJECT)
            .header(ContentType::TEXT_PLAIN)
            .body(email_body)
            .map_err(|e| format!("Gagal menyusun pesan email: {}", e))?;

        let creds = Credentials::new(smtp_user, smtp_pass);
        let mailer: AsyncSmtpTransport<Tokio1Executor> = if smtp_port == 465 {
            AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp_host)
                .map_err(|e| format!("Relay SSL gagal: {}", e))?
                .credentials(creds)
                .build()
        } else {
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp_host)
                .map_err(|e| format!("Relay STARTTLS gagal: {}", e))?
                .port(smtp_port)
                .credentials(creds)
                .build()
        };

        mailer
            .send(email)
            .await
            .map_err(|e| format!("Gagal mengirim email OTP: {}", e))?;
        tracing::info!(
            "✉️ [SMTP] Email OTP berhasil terkirim ke {}",
            recipient_email
        );
        return Ok(());
    }

    // 3. Fallback: di production wajib gagal (fail-fast), di non-prod hanya log tanpa bocorkan OTP
    let is_production = std::env::var("APP_ENV")
        .map(|v| v.trim().eq_ignore_ascii_case("production"))
        .unwrap_or(false);
    if is_production {
        tracing::error!(
            "❌ Gateway email (RESEND_API_KEY / SMTP_HOST) belum dikonfigurasi di production!"
        );
        return Err("Gateway email belum dikonfigurasi di production.".to_string());
    }

    tracing::warn!(
        "⚠️ Gateway email (RESEND_API_KEY / SMTP_HOST) belum dikonfigurasi; pengiriman email OTP ke {} dilewati.",
        recipient_email
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{build_recipient_mailbox, sanitize_display_name, OTP_EMAIL_SUBJECT};

    #[test]
    fn sanitizes_header_injection_and_keeps_otp_out_of_subject() {
        let dirty = "Budi\r\nBcc: evil@attacker.tld <bad>";
        let safe = sanitize_display_name(dirty);
        assert!(!safe.contains('\r') && !safe.contains('\n'));
        assert!(!safe.contains('<') && !safe.contains('>'));

        let mb = build_recipient_mailbox(dirty, "owner@usaha.id").expect("mailbox harus valid");
        assert_eq!(mb.email.to_string(), "owner@usaha.id");
        assert!(!OTP_EMAIL_SUBJECT.chars().any(|c| c.is_ascii_digit()));
    }
}
