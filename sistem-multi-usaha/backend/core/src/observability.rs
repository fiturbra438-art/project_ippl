use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, HeaderName, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use rand::Rng;
use std::net::{IpAddr, SocketAddr};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tracing::Instrument;

use crate::ratelimit::extract_client_ip_with_hops;
use crate::state::AppState;

pub const X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");

const LATENCY_BUCKETS_MICROS: [u64; 11] = [
    5_000,      // 0.005s
    10_000,     // 0.01s
    25_000,     // 0.025s
    50_000,     // 0.05s
    100_000,    // 0.1s
    250_000,    // 0.25s
    500_000,    // 0.5s
    1_000_000,  // 1.0s
    2_500_000,  // 2.5s
    5_000_000,  // 5.0s
    10_000_000, // 10.0s
];

const LATENCY_BUCKET_LABELS: [&str; 11] = [
    "0.005", "0.01", "0.025", "0.05", "0.1", "0.25", "0.5", "1", "2.5", "5", "10",
];

static REQ_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct RequestId(pub String);

pub fn sanitize_or_generate_request_id(headers: &HeaderMap) -> String {
    if let Some(raw) = headers.get(&X_REQUEST_ID).and_then(|v| v.to_str().ok()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty()
            && trimmed.len() <= 128
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
        {
            return trimmed.to_string();
        }
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    let seq = REQ_SEQ.fetch_add(1, Ordering::Relaxed);
    let rnd: u32 = rand::thread_rng().gen();
    format!("req-{ts:x}-{seq:x}-{rnd:08x}")
}

pub fn is_internal_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => {
            if v6.is_loopback() {
                return true;
            }
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return mapped.is_loopback() || mapped.is_private() || mapped.is_link_local();
            }
            // Unique Local Address (fc00::/7) atau Link-Local (fe80::/10)
            let seg0 = v6.segments()[0];
            (seg0 & 0xfe00) == 0xfc00 || (seg0 & 0xffc0) == 0xfe80
        }
    }
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn check_metrics_access(
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
    trust_proxy_headers: bool,
    trust_cloudflare_headers: bool,
    trusted_proxy_hops: usize,
    metrics_bearer_token: Option<&str>,
    is_production: bool,
) -> Result<(), StatusCode> {
    if let Some(expected) = metrics_bearer_token.filter(|t| !t.is_empty()) {
        let provided = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .map(str::trim);
        return match provided {
            Some(tok) if constant_time_str_eq(tok, expected) => Ok(()),
            _ => Err(StatusCode::UNAUTHORIZED),
        };
    }

    // Di mode production tanpa METRICS_BEARER_TOKEN, hanya izinkan loopback langsung
    // (127.0.0.1 / ::1) tanpa header proxy publik agar traffic Cloudflare Tunnel/Docker
    // tidak dapat mengakses /metrics secara publik.
    if is_production {
        let peer_loopback = peer_addr.is_some_and(|addr| addr.ip().is_loopback());
        if !peer_loopback {
            return Err(StatusCode::FORBIDDEN);
        }
        let has_proxy_header = headers.contains_key("cf-connecting-ip")
            || headers.contains_key("x-forwarded-for")
            || headers.contains_key("x-real-ip");
        if has_proxy_header {
            let forwarded =
                extract_client_ip_with_hops(headers, peer_addr, true, true, trusted_proxy_hops);
            match forwarded.parse::<IpAddr>() {
                Ok(ip) if ip.is_loopback() => {}
                _ => return Err(StatusCode::FORBIDDEN),
            }
        }
        return Ok(());
    }

    let peer_internal = match peer_addr {
        Some(addr) => is_internal_ip(addr.ip()),
        None => true,
    };
    if !peer_internal {
        return Err(StatusCode::FORBIDDEN);
    }

    if trust_proxy_headers {
        let client_ip_str = extract_client_ip_with_hops(
            headers,
            peer_addr,
            true,
            trust_cloudflare_headers,
            trusted_proxy_hops,
        );
        match client_ip_str.parse::<IpAddr>() {
            Ok(ip) if is_internal_ip(ip) => Ok(()),
            Ok(_) => Err(StatusCode::FORBIDDEN),
            Err(_) if peer_addr.is_none() => Ok(()),
            Err(_) => Err(StatusCode::FORBIDDEN),
        }
    } else {
        Ok(())
    }
}

pub struct AppMetrics {
    requests_total: AtomicU64,
    status_counts: Box<[AtomicU64; 600]>,
    latency_buckets: [AtomicU64; 11],
    latency_inf: AtomicU64,
    latency_sum_micros: AtomicU64,
    db_errors_total: AtomicU64,
    checkout_failures_total: AtomicU64,
    refund_failures_total: AtomicU64,
    auth_login_failures_total: AtomicU64,
    auth_otp_failures_total: AtomicU64,
}

impl Default for AppMetrics {
    fn default() -> Self {
        Self::new()
    }
}

impl AppMetrics {
    pub fn new() -> Self {
        let status_vec: Vec<AtomicU64> = (0..600).map(|_| AtomicU64::new(0)).collect();
        let status_counts: Box<[AtomicU64; 600]> = status_vec
            .into_boxed_slice()
            .try_into()
            .expect("status array length 600");
        Self {
            requests_total: AtomicU64::new(0),
            status_counts,
            latency_buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            latency_inf: AtomicU64::new(0),
            latency_sum_micros: AtomicU64::new(0),
            db_errors_total: AtomicU64::new(0),
            checkout_failures_total: AtomicU64::new(0),
            refund_failures_total: AtomicU64::new(0),
            auth_login_failures_total: AtomicU64::new(0),
            auth_otp_failures_total: AtomicU64::new(0),
        }
    }

    pub fn inc_db_error(&self) {
        self.db_errors_total.fetch_add(1, Ordering::Relaxed);
    }

    #[allow(dead_code)]
    pub fn inc_checkout_failure(&self) {
        self.checkout_failures_total.fetch_add(1, Ordering::Relaxed);
    }

    #[allow(dead_code)]
    pub fn inc_refund_failure(&self) {
        self.refund_failures_total.fetch_add(1, Ordering::Relaxed);
    }

    #[allow(dead_code)]
    pub fn inc_login_failure(&self) {
        self.auth_login_failures_total
            .fetch_add(1, Ordering::Relaxed);
    }

    #[allow(dead_code)]
    pub fn inc_otp_failure(&self) {
        self.auth_otp_failures_total.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record_http_request(&self, method: &str, path: &str, status: u16, elapsed: Duration) {
        self.requests_total.fetch_add(1, Ordering::Relaxed);
        if (status as usize) < self.status_counts.len() {
            self.status_counts[status as usize].fetch_add(1, Ordering::Relaxed);
        }

        let micros = elapsed.as_micros().min(u64::MAX as u128) as u64;
        self.latency_sum_micros.fetch_add(micros, Ordering::Relaxed);
        self.latency_inf.fetch_add(1, Ordering::Relaxed);
        for (idx, &bound) in LATENCY_BUCKETS_MICROS.iter().enumerate() {
            if micros <= bound {
                self.latency_buckets[idx].fetch_add(1, Ordering::Relaxed);
            }
        }

        if status >= 400 && method == "POST" {
            if path == "/api/pos/checkout" {
                self.checkout_failures_total.fetch_add(1, Ordering::Relaxed);
            } else if path.starts_with("/api/transaksi/") && path.ends_with("/refund") {
                self.refund_failures_total.fetch_add(1, Ordering::Relaxed);
            } else if matches!(
                path,
                "/api/auth/owner/login" | "/api/auth/karyawan/login" | "/api/auth/owner/register"
            ) {
                self.auth_login_failures_total
                    .fetch_add(1, Ordering::Relaxed);
            } else if matches!(
                path,
                "/api/auth/owner/verify-2fa" | "/api/auth/owner/resend-otp"
            ) {
                self.auth_otp_failures_total.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn render_prometheus(&self) -> String {
        let mut out = String::with_capacity(2048);

        let total_req = self.requests_total.load(Ordering::Relaxed);
        out.push_str("# HELP ippl_http_requests_total Total HTTP requests processed.\n");
        out.push_str("# TYPE ippl_http_requests_total counter\n");
        out.push_str(&format!("ippl_http_requests_total {total_req}\n"));

        out.push_str("# HELP ippl_http_responses_total Total HTTP responses by status code.\n");
        out.push_str("# TYPE ippl_http_responses_total counter\n");
        let mut class_2xx = 0u64;
        let mut class_3xx = 0u64;
        let mut class_4xx = 0u64;
        let mut class_5xx = 0u64;
        for code in 100..600usize {
            let count = self.status_counts[code].load(Ordering::Relaxed);
            if count > 0 {
                out.push_str(&format!(
                    "ippl_http_responses_total{{status=\"{code}\"}} {count}\n"
                ));
                match code / 100 {
                    2 => class_2xx += count,
                    3 => class_3xx += count,
                    4 => class_4xx += count,
                    5 => class_5xx += count,
                    _ => {}
                }
            }
        }

        out.push_str(
            "# HELP ippl_http_responses_by_class_total Total HTTP responses by status class.\n",
        );
        out.push_str("# TYPE ippl_http_responses_by_class_total counter\n");
        out.push_str(&format!(
            "ippl_http_responses_by_class_total{{status_class=\"2xx\"}} {class_2xx}\n"
        ));
        out.push_str(&format!(
            "ippl_http_responses_by_class_total{{status_class=\"3xx\"}} {class_3xx}\n"
        ));
        out.push_str(&format!(
            "ippl_http_responses_by_class_total{{status_class=\"4xx\"}} {class_4xx}\n"
        ));
        out.push_str(&format!(
            "ippl_http_responses_by_class_total{{status_class=\"5xx\"}} {class_5xx}\n"
        ));

        out.push_str(
            "# HELP ippl_http_request_duration_seconds HTTP request latency in seconds.\n",
        );
        out.push_str("# TYPE ippl_http_request_duration_seconds histogram\n");
        for (idx, label) in LATENCY_BUCKET_LABELS.iter().enumerate() {
            let val = self.latency_buckets[idx].load(Ordering::Relaxed);
            out.push_str(&format!(
                "ippl_http_request_duration_seconds_bucket{{le=\"{label}\"}} {val}\n"
            ));
        }
        let inf = self.latency_inf.load(Ordering::Relaxed);
        let sum_secs = self.latency_sum_micros.load(Ordering::Relaxed) as f64 / 1_000_000.0;
        out.push_str(&format!(
            "ippl_http_request_duration_seconds_bucket{{le=\"+Inf\"}} {inf}\n"
        ));
        out.push_str(&format!(
            "ippl_http_request_duration_seconds_sum {sum_secs:.6}\n"
        ));
        out.push_str(&format!("ippl_http_request_duration_seconds_count {inf}\n"));

        let db_err = self.db_errors_total.load(Ordering::Relaxed);
        out.push_str("# HELP ippl_db_errors_total Total PostgreSQL database errors.\n");
        out.push_str("# TYPE ippl_db_errors_total counter\n");
        out.push_str(&format!("ippl_db_errors_total {db_err}\n"));

        let checkout_fail = self.checkout_failures_total.load(Ordering::Relaxed);
        out.push_str("# HELP ippl_checkout_failures_total Total failed POS checkout requests.\n");
        out.push_str("# TYPE ippl_checkout_failures_total counter\n");
        out.push_str(&format!("ippl_checkout_failures_total {checkout_fail}\n"));

        let refund_fail = self.refund_failures_total.load(Ordering::Relaxed);
        out.push_str("# HELP ippl_refund_failures_total Total failed refund requests.\n");
        out.push_str("# TYPE ippl_refund_failures_total counter\n");
        out.push_str(&format!("ippl_refund_failures_total {refund_fail}\n"));

        let login_fail = self.auth_login_failures_total.load(Ordering::Relaxed);
        out.push_str(
            "# HELP ippl_auth_login_failures_total Total failed login or registration requests.\n",
        );
        out.push_str("# TYPE ippl_auth_login_failures_total counter\n");
        out.push_str(&format!("ippl_auth_login_failures_total {login_fail}\n"));

        let otp_fail = self.auth_otp_failures_total.load(Ordering::Relaxed);
        out.push_str(
            "# HELP ippl_auth_otp_failures_total Total failed or rate-limited OTP requests.\n",
        );
        out.push_str("# TYPE ippl_auth_otp_failures_total counter\n");
        out.push_str(&format!("ippl_auth_otp_failures_total {otp_fail}\n"));

        out
    }
}

pub async fn request_observability_middleware(
    State(state): State<Arc<AppState>>,
    mut request: Request,
    next: Next,
) -> Response {
    let req_id = sanitize_or_generate_request_id(request.headers());
    if let Ok(hv) = HeaderValue::from_str(&req_id) {
        request.headers_mut().insert(X_REQUEST_ID.clone(), hv);
    }
    request.extensions_mut().insert(RequestId(req_id.clone()));

    let method = request.method().as_str().to_string();
    let path = request.uri().path().to_string();
    let start = Instant::now();

    let span = tracing::info_span!(
        "http_request",
        request_id = %req_id,
        method = %method,
        path = %path
    );

    let mut response = async move {
        let resp = next.run(request).await;
        let elapsed = start.elapsed();
        let status = resp.status().as_u16();
        if path != "/metrics" {
            state
                .metrics
                .record_http_request(&method, &path, status, elapsed);
        }
        tracing::info!(
            status = status,
            latency_ms = elapsed.as_millis() as u64,
            "http request selesai"
        );
        resp
    }
    .instrument(span)
    .await;

    if let Ok(hv) = HeaderValue::from_str(&req_id) {
        response.headers_mut().insert(X_REQUEST_ID.clone(), hv);
    }
    response
}

pub async fn metrics_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let peer_addr = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0);

    if let Err(status) = check_metrics_access(
        &headers,
        peer_addr,
        state.auth_config.trust_proxy_headers,
        state.auth_config.trust_cloudflare_headers,
        state.auth_config.trusted_proxy_hops,
        state.metrics_bearer_token.as_deref(),
        state.is_production,
    ) {
        return (status, "metrics access denied").into_response();
    }

    let body = state.metrics.render_prometheus();
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            "text/plain; version=0.0.4; charset=utf-8",
        )],
        body,
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_valid_incoming_request_id_and_replaces_invalid() {
        let mut headers = HeaderMap::new();
        headers.insert(&X_REQUEST_ID, HeaderValue::from_static("corr-abc_123:xyz"));
        assert_eq!(
            sanitize_or_generate_request_id(&headers),
            "corr-abc_123:xyz"
        );

        // Header dengan spasi/karakter berbahaya ditolak dan diganti ID baru
        headers.insert(&X_REQUEST_ID, HeaderValue::from_static("bad id with space"));
        let generated = sanitize_or_generate_request_id(&headers);
        assert!(generated.starts_with("req-"));
        assert_ne!(generated, "bad id with space");
    }

    #[test]
    fn metrics_access_enforces_bearer_token_and_internal_ip() {
        let mut headers = HeaderMap::new();
        let public_peer: SocketAddr = "198.51.100.20:44321".parse().unwrap();
        let private_peer: SocketAddr = "172.18.0.5:39100".parse().unwrap();
        let loopback_peer: SocketAddr = "127.0.0.1:39100".parse().unwrap();

        // Production tanpa token: IP publik & Docker private IP ditolak, hanya loopback langsung diizinkan
        assert_eq!(
            check_metrics_access(&headers, Some(public_peer), false, false, 1, None, true),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(
            check_metrics_access(&headers, Some(private_peer), false, false, 1, None, true),
            Err(StatusCode::FORBIDDEN)
        );
        assert!(
            check_metrics_access(&headers, Some(loopback_peer), false, false, 1, None, true)
                .is_ok()
        );

        // Non-production tanpa token: private Docker IP diizinkan jika tanpa header proxy publik
        assert!(
            check_metrics_access(&headers, Some(private_peer), false, false, 1, None, false)
                .is_ok()
        );

        // Di balik Cloudflare / reverse proxy: CF-Connecting-IP publik wajib ditolak
        headers.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.88"));
        assert_eq!(
            check_metrics_access(&headers, Some(private_peer), true, true, 1, None, false),
            Err(StatusCode::FORBIDDEN)
        );
        assert_eq!(
            check_metrics_access(&headers, Some(loopback_peer), true, true, 1, None, true),
            Err(StatusCode::FORBIDDEN)
        );

        // Jika METRICS_BEARER_TOKEN diset, wajib cocok
        assert_eq!(
            check_metrics_access(
                &headers,
                Some(private_peer),
                true,
                true,
                1,
                Some("secret-metrics-token"),
                true
            ),
            Err(StatusCode::UNAUTHORIZED)
        );
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer secret-metrics-token"),
        );
        assert!(check_metrics_access(
            &headers,
            Some(public_peer),
            true,
            true,
            1,
            Some("secret-metrics-token"),
            true
        )
        .is_ok());
    }

    #[test]
    fn prometheus_exposition_contains_expected_counters_and_histograms() {
        let m = AppMetrics::new();
        m.record_http_request("GET", "/ready", 200, Duration::from_millis(8));
        m.record_http_request("POST", "/api/pos/checkout", 400, Duration::from_millis(22));
        m.record_http_request(
            "POST",
            "/api/transaksi/9/refund",
            409,
            Duration::from_millis(14),
        );
        m.record_http_request(
            "POST",
            "/api/auth/owner/login",
            401,
            Duration::from_millis(35),
        );
        m.record_http_request(
            "POST",
            "/api/auth/owner/verify-2fa",
            429,
            Duration::from_millis(3),
        );
        m.inc_db_error();

        let text = m.render_prometheus();
        assert!(text.contains("ippl_http_requests_total 5"));
        assert!(text.contains("ippl_http_responses_total{status=\"200\"} 1"));
        assert!(text.contains("ippl_http_responses_by_class_total{status_class=\"4xx\"} 4"));
        assert!(text.contains("ippl_http_request_duration_seconds_count 5"));
        assert!(text.contains("ippl_db_errors_total 1"));
        assert!(text.contains("ippl_checkout_failures_total 1"));
        assert!(text.contains("ippl_refund_failures_total 1"));
        assert!(text.contains("ippl_auth_login_failures_total 1"));
        assert!(text.contains("ippl_auth_otp_failures_total 1"));
    }
}
