use axum::http::HeaderMap;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_AUTH_RATE_LIMIT_IP_MAX: usize = 50;
pub const DEFAULT_AUTH_RATE_LIMIT_ACCOUNT_MAX: usize = 10;
pub const DEFAULT_AUTH_RATE_LIMIT_WINDOW_SECS: u64 = 900;
pub const DEFAULT_OTP_COOLDOWN_SECS: u64 = 60;
pub const DEFAULT_TRUSTED_PROXY_HOPS: usize = 1;

const SWEEP_OP_INTERVAL: usize = 64;
const MAX_TRACKED_KEYS: usize = 8192;
const SWEEP_MIN_AGE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AuthSecurityConfig {
    pub ip_max: usize,
    pub account_max: usize,
    pub window: Duration,
    pub otp_cooldown: Duration,
    pub trust_proxy_headers: bool,
    pub trust_cloudflare_headers: bool,
    pub trusted_proxy_hops: usize,
}

impl Default for AuthSecurityConfig {
    fn default() -> Self {
        Self {
            ip_max: DEFAULT_AUTH_RATE_LIMIT_IP_MAX,
            account_max: DEFAULT_AUTH_RATE_LIMIT_ACCOUNT_MAX,
            window: Duration::from_secs(DEFAULT_AUTH_RATE_LIMIT_WINDOW_SECS),
            otp_cooldown: Duration::from_secs(DEFAULT_OTP_COOLDOWN_SECS),
            trust_proxy_headers: false,
            trust_cloudflare_headers: false,
            trusted_proxy_hops: DEFAULT_TRUSTED_PROXY_HOPS,
        }
    }
}

impl AuthSecurityConfig {
    pub fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    pub fn from_lookup<F>(mut lookup: F) -> Self
    where
        F: FnMut(&str) -> Option<String>,
    {
        let parse_usize = |raw: Option<String>, default: usize| -> usize {
            raw.and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|&n| n > 0)
                .unwrap_or(default)
        };
        let parse_u64 = |raw: Option<String>, default: u64| -> u64 {
            raw.and_then(|v| v.trim().parse::<u64>().ok())
                .filter(|&n| n > 0)
                .unwrap_or(default)
        };
        let parse_bool = |raw: Option<String>| -> bool {
            raw.map(|v| {
                let s = v.trim();
                s.eq_ignore_ascii_case("true") || s == "1"
            })
            .unwrap_or(false)
        };

        let ip_max = parse_usize(
            lookup("AUTH_RATE_LIMIT_IP_MAX"),
            DEFAULT_AUTH_RATE_LIMIT_IP_MAX,
        );
        let account_max = parse_usize(
            lookup("AUTH_RATE_LIMIT_ACCOUNT_MAX"),
            DEFAULT_AUTH_RATE_LIMIT_ACCOUNT_MAX,
        );
        let window_secs = parse_u64(
            lookup("AUTH_RATE_LIMIT_WINDOW_SECS"),
            DEFAULT_AUTH_RATE_LIMIT_WINDOW_SECS,
        );
        let otp_cooldown_secs = parse_u64(lookup("OTP_COOLDOWN_SECS"), DEFAULT_OTP_COOLDOWN_SECS);
        let trust_proxy_headers = parse_bool(lookup("TRUST_PROXY_HEADERS"));
        let trust_cloudflare_headers = parse_bool(lookup("TRUST_CLOUDFLARE_HEADERS"));
        let trusted_proxy_hops = parse_usize(
            lookup("TRUSTED_PROXY_HOPS"),
            DEFAULT_TRUSTED_PROXY_HOPS,
        );

        Self {
            ip_max,
            account_max,
            window: Duration::from_secs(window_secs),
            otp_cooldown: Duration::from_secs(otp_cooldown_secs),
            trust_proxy_headers,
            trust_cloudflare_headers,
            trusted_proxy_hops,
        }
    }
}

pub fn extract_client_ip(
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
    trust_proxy_headers: bool,
) -> String {
    extract_client_ip_with_cloudflare(headers, peer_addr, trust_proxy_headers, false)
}

pub fn extract_client_ip_with_cloudflare(
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
    trust_proxy_headers: bool,
    trust_cloudflare_headers: bool,
) -> String {
    extract_client_ip_with_hops(
        headers,
        peer_addr,
        trust_proxy_headers,
        trust_cloudflare_headers,
        DEFAULT_TRUSTED_PROXY_HOPS,
    )
}

pub fn extract_client_ip_with_hops(
    headers: &HeaderMap,
    peer_addr: Option<SocketAddr>,
    trust_proxy_headers: bool,
    trust_cloudflare_headers: bool,
    trusted_proxy_hops: usize,
) -> String {
    if trust_proxy_headers {
        if trust_cloudflare_headers {
            if let Some(cf_ip) = headers
                .get("cf-connecting-ip")
                .and_then(|h| h.to_str().ok())
            {
                if let Ok(ip) = cf_ip.trim().parse::<IpAddr>() {
                    return ip.to_string();
                }
            }
        }
        // Prioritaskan X-Real-IP yang ditulis otoritatif oleh reverse proxy (Caddy: {remote_host})
        // sebelum fallback ke X-Forwarded-For agar prefix spoofed tidak dapat mem-bypass rate limiter.
        if let Some(xri) = headers.get("x-real-ip").and_then(|h| h.to_str().ok()) {
            if let Ok(ip) = xri.trim().parse::<IpAddr>() {
                return ip.to_string();
            }
        }
        if let Some(xff) = headers.get("x-forwarded-for").and_then(|h| h.to_str().ok()) {
            // Baca dari sisi kanan sesuai jumlah trusted proxy hops agar IP spoofed di sisi kiri diabaikan.
            let valid_ips: Vec<IpAddr> = xff
                .split(',')
                .filter_map(|part| part.trim().parse::<IpAddr>().ok())
                .collect();
            if !valid_ips.is_empty() {
                let hops = trusted_proxy_hops.max(1);
                let idx = valid_ips.len().saturating_sub(hops);
                return valid_ips[idx].to_string();
            }
        }
    }
    peer_addr
        .map(|addr| addr.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

#[derive(Default)]
struct Bucket {
    timestamps: Vec<Instant>,
    window: Duration,
}

#[derive(Default)]
struct LimiterStore {
    buckets: HashMap<String, Bucket>,
    ops_since_sweep: usize,
    last_sweep: Option<Instant>,
}

impl LimiterStore {
    fn maybe_sweep(&mut self, now: Instant) {
        self.ops_since_sweep = self.ops_since_sweep.saturating_add(1);
        let due_by_time = self
            .last_sweep
            .map(|last| now.saturating_duration_since(last) >= SWEEP_MIN_AGE)
            .unwrap_or(false);
        let over_cap = self.buckets.len() >= MAX_TRACKED_KEYS;
        if self.ops_since_sweep >= SWEEP_OP_INTERVAL || due_by_time || over_cap {
            self.sweep_expired(now);
            if self.buckets.len() >= MAX_TRACKED_KEYS {
                // Hard cap eviction: utamakan membuang entri spray ber-hit rendah yang paling lama
                // agar bucket akun/IP yang sedang diblokir (hit tinggi) tidak tereviction sebelum window berakhir.
                let drop_count = self.buckets.len() / 4;
                let mut candidates: Vec<(String, usize, Instant)> = self
                    .buckets
                    .iter()
                    .map(|(k, b)| {
                        (
                            k.clone(),
                            b.timestamps.len(),
                            b.timestamps.last().copied().unwrap_or(now),
                        )
                    })
                    .collect();
                candidates.sort_by_key(|(_, hits, ts)| (*hits, *ts));
                for (k, _, _) in candidates.into_iter().take(drop_count) {
                    self.buckets.remove(&k);
                }
            }
        }
    }

    fn sweep_expired(&mut self, now: Instant) {
        self.buckets.retain(|_, bucket| {
            let win = bucket.window;
            bucket
                .timestamps
                .retain(|seen| now.saturating_duration_since(*seen) < win);
            !bucket.timestamps.is_empty()
        });
        self.ops_since_sweep = 0;
        self.last_sweep = Some(now);
    }

    fn count_active(&mut self, key: &str, window: Duration, now: Instant) -> usize {
        if let Some(bucket) = self.buckets.get_mut(key) {
            bucket.window = bucket.window.max(window);
            bucket
                .timestamps
                .retain(|seen| now.saturating_duration_since(*seen) < window);
            let len = bucket.timestamps.len();
            if len == 0 {
                self.buckets.remove(key);
            }
            len
        } else {
            0
        }
    }

    fn record_hit(&mut self, key: &str, window: Duration, now: Instant) {
        let bucket = self.buckets.entry(key.to_string()).or_default();
        bucket.window = bucket.window.max(window);
        bucket.timestamps.push(now);
    }
}

#[derive(Default)]
pub struct RateLimiter {
    store: Mutex<LimiterStore>,
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allow(&self, key: &str, max: usize, window: Duration) -> bool {
        self.allow_at(key, max, window, Instant::now())
    }

    pub fn cooldown(&self, key: &str, period: Duration) -> bool {
        self.allow_at(key, 1, period, Instant::now())
    }

    pub fn allow_ip_and_account(
        &self,
        action: &str,
        ip: &str,
        account: &str,
        cfg: &AuthSecurityConfig,
    ) -> bool {
        self.allow_ip_and_account_at(action, ip, account, cfg, Instant::now())
    }

    #[allow(dead_code)]
    pub fn tracked_keys(&self) -> usize {
        let store = match self.store.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        store.buckets.len()
    }

    fn allow_at(&self, key: &str, max: usize, window: Duration, now: Instant) -> bool {
        if max == 0 {
            return false;
        }
        let mut store = match self.store.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if store.last_sweep.is_none() {
            store.last_sweep = Some(now);
        }
        store.maybe_sweep(now);
        if store.count_active(key, window, now) >= max {
            return false;
        }
        store.record_hit(key, window, now);
        true
    }

    fn allow_ip_and_account_at(
        &self,
        action: &str,
        ip: &str,
        account: &str,
        cfg: &AuthSecurityConfig,
        now: Instant,
    ) -> bool {
        if cfg.ip_max == 0 || cfg.account_max == 0 {
            return false;
        }
        let ip_key = format!("{action}:ip:{ip}");
        let account_key = format!("{action}:akun:{account}");
        let mut store = match self.store.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        if store.last_sweep.is_none() {
            store.last_sweep = Some(now);
        }
        store.maybe_sweep(now);
        let account_hits = store.count_active(&account_key, cfg.window, now);
        let ip_hits = store.count_active(&ip_key, cfg.window, now);
        if account_hits >= cfg.account_max || ip_hits >= cfg.ip_max {
            return false;
        }
        store.record_hit(&account_key, cfg.window, now);
        store.record_hit(&ip_key, cfg.window, now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    #[test]
    fn blocks_after_limit_and_resets_after_window() {
        let limiter = RateLimiter::new();
        let window = Duration::from_secs(60);
        let start = Instant::now();
        assert!(limiter.allow_at("login:alice", 2, window, start));
        assert!(limiter.allow_at("login:alice", 2, window, start));
        assert!(!limiter.allow_at("login:alice", 2, window, start));
        assert!(limiter.allow_at("login:alice", 2, window, start + window));
    }

    #[test]
    fn separates_accounts_and_keys() {
        let limiter = RateLimiter::new();
        let window = Duration::from_secs(60);
        let start = Instant::now();
        assert!(limiter.allow_at("login:alice", 1, window, start));
        assert!(!limiter.allow_at("login:alice", 1, window, start));
        assert!(limiter.allow_at("login:bob", 1, window, start));
        assert!(limiter.allow_at("verify:alice", 1, window, start));
    }

    #[test]
    fn cooldown_holds_then_expires() {
        let limiter = RateLimiter::new();
        let period = Duration::from_secs(30);
        let start = Instant::now();
        assert!(limiter.allow_at("otp:alice", 1, period, start));
        assert!(!limiter.allow_at("otp:alice", 1, period, start));
        assert!(limiter.allow_at("otp:alice", 1, period, start + period));
    }

    #[test]
    fn different_accounts_on_same_ip_remain_accessible_until_ip_cap() {
        let limiter = RateLimiter::new();
        let cfg = AuthSecurityConfig {
            ip_max: 5,
            account_max: 2,
            window: Duration::from_secs(900),
            otp_cooldown: Duration::from_secs(60),
            trust_proxy_headers: false,
            trust_cloudflare_headers: false,
            trusted_proxy_hops: DEFAULT_TRUSTED_PROXY_HOPS,
        };
        let start = Instant::now();
        let shared_ip = "203.0.113.10";

        // Alice menghabiskan kuota akunnya (2), lalu mencoba berkali-kali lagi
        assert!(limiter.allow_ip_and_account_at("login", shared_ip, "alice@test.id", &cfg, start));
        assert!(limiter.allow_ip_and_account_at("login", shared_ip, "alice@test.id", &cfg, start));
        for _ in 0..10 {
            assert!(!limiter.allow_ip_and_account_at(
                "login",
                shared_ip,
                "alice@test.id",
                &cfg,
                start
            ));
        }

        // Bob dan Charlie pada IP yang sama tetap bisa login karena kuota IP belum habis
        assert!(limiter.allow_ip_and_account_at("login", shared_ip, "bob@test.id", &cfg, start));
        assert!(limiter.allow_ip_and_account_at("login", shared_ip, "bob@test.id", &cfg, start));
        assert!(limiter.allow_ip_and_account_at(
            "login",
            shared_ip,
            "charlie@test.id",
            &cfg,
            start
        ));

        // Percobaan ke-6 dari IP yang sama ditolak oleh batas IP (ip_max = 5)
        assert!(!limiter.allow_ip_and_account_at("login", shared_ip, "dave@test.id", &cfg, start));

        // Setelah window habis, baik Alice maupun Dave kembali diizinkan
        let after = start + cfg.window;
        assert!(limiter.allow_ip_and_account_at("login", shared_ip, "alice@test.id", &cfg, after));
        assert!(limiter.allow_ip_and_account_at("login", shared_ip, "dave@test.id", &cfg, after));
    }

    #[test]
    fn evicts_expired_entries_to_keep_memory_bounded() {
        let limiter = RateLimiter::new();
        let window = Duration::from_secs(30);
        let start = Instant::now();

        for idx in 0..80 {
            assert!(limiter.allow_at(&format!("ephemeral:{idx}"), 3, window, start));
        }
        assert!(limiter.tracked_keys() > 0);

        // Setelah melewati window dan memicu sweep ringan, seluruh entri lama dibersihkan
        let later = start + Duration::from_secs(61);
        assert!(limiter.allow_at("active:key", 3, window, later));
        assert_eq!(limiter.tracked_keys(), 1);
    }

    #[test]
    fn loads_auth_security_config_from_env_and_defaults() {
        let defaults = AuthSecurityConfig::from_lookup(|_| None);
        assert_eq!(defaults, AuthSecurityConfig::default());
        assert_eq!(defaults.ip_max, 50);
        assert_eq!(defaults.account_max, 10);
        assert_eq!(defaults.window, Duration::from_secs(900));
        assert_eq!(defaults.otp_cooldown, Duration::from_secs(60));
        assert!(!defaults.trust_proxy_headers);
        assert!(!defaults.trust_cloudflare_headers);
        assert_eq!(defaults.trusted_proxy_hops, 1);

        let custom = AuthSecurityConfig::from_lookup(|key| match key {
            "AUTH_RATE_LIMIT_IP_MAX" => Some("120".to_string()),
            "AUTH_RATE_LIMIT_ACCOUNT_MAX" => Some("7".to_string()),
            "AUTH_RATE_LIMIT_WINDOW_SECS" => Some("300".to_string()),
            "OTP_COOLDOWN_SECS" => Some("45".to_string()),
            "TRUST_PROXY_HEADERS" => Some("true".to_string()),
            "TRUST_CLOUDFLARE_HEADERS" => Some("true".to_string()),
            "TRUSTED_PROXY_HOPS" => Some("2".to_string()),
            _ => None,
        });
        assert_eq!(custom.ip_max, 120);
        assert_eq!(custom.account_max, 7);
        assert_eq!(custom.window, Duration::from_secs(300));
        assert_eq!(custom.otp_cooldown, Duration::from_secs(45));
        assert!(custom.trust_proxy_headers);
        assert!(custom.trust_cloudflare_headers);
        assert_eq!(custom.trusted_proxy_hops, 2);

        // Nilai tidak valid / nol jatuh kembali ke default aman
        let invalid = AuthSecurityConfig::from_lookup(|key| match key {
            "AUTH_RATE_LIMIT_IP_MAX" => Some("0".to_string()),
            "AUTH_RATE_LIMIT_ACCOUNT_MAX" => Some("bukan_angka".to_string()),
            "AUTH_RATE_LIMIT_WINDOW_SECS" => Some("0".to_string()),
            "OTP_COOLDOWN_SECS" => Some("-5".to_string()),
            "TRUST_PROXY_HEADERS" => Some("no".to_string()),
            _ => None,
        });
        assert_eq!(invalid, AuthSecurityConfig::default());
    }

    #[test]
    fn extracts_client_ip_safely_with_and_without_trusted_proxy() {
        let peer: SocketAddr = "10.0.0.2:54321".parse().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "cf-connecting-ip",
            HeaderValue::from_static("1.2.3.4"),
        );
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("198.51.100.42, 10.0.0.1"),
        );
        headers.insert("x-real-ip", HeaderValue::from_static("198.51.100.99"));

        // Default TRUST_PROXY_HEADERS=false mengabaikan header spoofed dan memakai ConnectInfo
        assert_eq!(
            extract_client_ip(&headers, Some(peer), false),
            "10.0.0.2".to_string()
        );

        // Saat TRUST_PROXY_HEADERS=true (tanpa Cloudflare), abaikan CF-Connecting-IP dan prioritaskan X-Real-IP (Caddy)
        assert_eq!(
            extract_client_ip(&headers, Some(peer), true),
            "198.51.100.99".to_string()
        );

        // Hanya baca CF-Connecting-IP bila TRUST_CLOUDFLARE_HEADERS=true
        assert_eq!(
            extract_client_ip_with_cloudflare(&headers, Some(peer), true, true),
            "1.2.3.4".to_string()
        );

        // Jika X-Real-IP tidak ada, baca X-Forwarded-For dari sisi kanan sesuai trusted_proxy_hops
        // sehingga IP spoofed di sisi kiri (9.9.9.9) tidak mem-bypass rate limiter.
        let mut only_xff = HeaderMap::new();
        only_xff.insert(
            "x-forwarded-for",
            HeaderValue::from_static("9.9.9.9, 198.51.100.42, 10.0.0.1"),
        );
        assert_eq!(
            extract_client_ip(&only_xff, Some(peer), true),
            "10.0.0.1".to_string()
        );
        assert_eq!(
            extract_client_ip_with_hops(&only_xff, Some(peer), true, false, 2),
            "198.51.100.42".to_string()
        );

        let mut only_real = HeaderMap::new();
        only_real.insert("x-forwarded-for", HeaderValue::from_static("malformed-ip"));
        only_real.insert("x-real-ip", HeaderValue::from_static("203.0.113.77"));
        assert_eq!(
            extract_client_ip(&only_real, Some(peer), true),
            "203.0.113.77".to_string()
        );

        let mut garbage = HeaderMap::new();
        garbage.insert("x-real-ip", HeaderValue::from_static("not-an-ip"));
        assert_eq!(
            extract_client_ip(&garbage, Some(peer), true),
            "10.0.0.2".to_string()
        );
    }

    #[test]
    fn evicts_oldest_entries_when_exceeding_hard_cap() {
        let limiter = RateLimiter::new();
        let window = Duration::from_secs(60);
        let start = Instant::now();
        for i in 0..(MAX_TRACKED_KEYS + 500) {
            let key = format!("ip:192.0.2.{i}");
            assert!(limiter.allow_at(&key, 5, window, start + Duration::from_millis(i as u64)));
        }
        let guard = limiter.store.lock().unwrap_or_else(|e| e.into_inner());
        assert!(
            guard.buckets.len() <= MAX_TRACKED_KEYS,
            "buckets len {} melebihi hard cap {}",
            guard.buckets.len(),
            MAX_TRACKED_KEYS
        );
    }

    #[test]
    fn hard_cap_eviction_preserves_high_hit_blocked_buckets_over_single_hit_spray() {
        let limiter = RateLimiter::new();
        let window = Duration::from_secs(900);
        let start = Instant::now();

        // Akun target terkena rate-limit (5 hit) di awal
        for _ in 0..5 {
            assert!(limiter.allow_at("owner-login:akun:target@test.id", 5, window, start));
        }
        assert!(!limiter.allow_at("owner-login:akun:target@test.id", 5, window, start));

        // Simulasikan flooding 8500 akun acak 1-hit untuk memicu hard-cap eviction
        for i in 0..(MAX_TRACKED_KEYS + 300) {
            let key = format!("owner-login:akun:spray{i}@test.id");
            assert!(limiter.allow_at(&key, 5, window, start + Duration::from_millis(i as u64 + 1)));
        }

        // Bucket target yang diblokir harus tetap bertahan dan tetap ditolak
        assert!(
            !limiter.allow_at(
                "owner-login:akun:target@test.id",
                5,
                window,
                start + Duration::from_secs(30)
            ),
            "Bucket ber-hit tinggi tidak boleh tergusur lebih dulu oleh key spray 1-hit"
        );
    }
}
