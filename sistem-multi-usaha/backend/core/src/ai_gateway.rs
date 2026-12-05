use axum::{
    body::{to_bytes, Body},
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use std::sync::Arc;

use crate::schemas::ApiResponse;
use crate::state::AppState;

const MAX_AI_BODY_BYTES: usize = 10 * 1024 * 1024;

pub(crate) fn validate_ai_gateway_path(raw_path: &str) -> Result<(), StatusCode> {
    let lower = raw_path.to_ascii_lowercase();
    if lower.contains("..")
        || lower.contains("%2e")
        || lower.contains("%2f")
        || lower.contains("%5c")
        || lower.contains('\\')
        || lower.contains("//")
        || raw_path.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(StatusCode::BAD_REQUEST);
    }

    let sub = raw_path
        .strip_prefix("/api/ai/")
        .or_else(|| raw_path.strip_prefix("/ai/"))
        .ok_or(StatusCode::NOT_FOUND)?;

    let segments: Vec<&str> = sub.split('/').collect();
    let is_digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());

    let allowed = match segments.as_slice() {
        ["chat"] | ["conversations"] => true,
        ["conversations", id, "messages"] if is_digits(id) => true,
        // Endpoint AI non-chat hanya tersedia di bawah prefix /api/ai/
        ["forecast", unit_id] if raw_path.starts_with("/api/ai/") && is_digits(unit_id) => true,
        ["forecast", unit_id, "products"]
            if raw_path.starts_with("/api/ai/") && is_digits(unit_id) =>
        {
            true
        }
        ["anomali"] | ["anomali", "resolve"] | ["reallocation"] | ["portfolio"] | ["what-if"]
            if raw_path.starts_with("/api/ai/") =>
        {
            true
        }
        _ => false,
    };

    if allowed {
        Ok(())
    } else {
        Err(StatusCode::NOT_FOUND)
    }
}

pub async fn forward_ai_request(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Response {
    let raw_path = request.uri().path();
    let is_ai_prefix = raw_path.starts_with("/api/ai/") || raw_path.starts_with("/ai/");
    if !is_ai_prefix {
        return next.run(request).await;
    }

    if let Err(status) = validate_ai_gateway_path(raw_path) {
        let message = if status == StatusCode::BAD_REQUEST {
            "Path permintaan AI tidak valid."
        } else {
            "Endpoint AI tidak ditemukan."
        };
        return ai_error(status, message);
    }

    let Some(base_url) = state.ai_service_url.as_deref() else {
        return next.run(request).await;
    };

    let (parts, body) = request.into_parts();
    let body_bytes = match to_bytes(body, MAX_AI_BODY_BYTES).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return ai_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "Permintaan AI melebihi batas ukuran yang diizinkan.",
            )
        }
    };

    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|value| value.as_str().to_string())
        .unwrap_or_else(|| parts.uri.path().to_string());
    let url = format!("{}{}", base_url.trim_end_matches('/'), path_and_query);
    let reqwest_method = reqwest::Method::from_bytes(parts.method.as_str().as_bytes())
        .unwrap_or(reqwest::Method::GET);

    let mut builder = state.http.request(reqwest_method, url);
    if let Some(auth) = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
    {
        builder = builder.header(header::AUTHORIZATION, auth);
    }
    if let Some(platform) = parts
        .headers
        .get("x-client-platform")
        .and_then(|value| value.to_str().ok())
    {
        builder = builder.header("x-client-platform", platform);
    }
    if let Some(req_id) = parts
        .headers
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
    {
        builder = builder.header("x-request-id", req_id);
    }
    if !body_bytes.is_empty() {
        builder = builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(body_bytes.clone());
    }

    match builder.send().await {
        Ok(response) => {
            let status =
                StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
            let content_type = response.headers().get(header::CONTENT_TYPE).cloned();

            match response.bytes().await {
                Ok(bytes) => {
                    let mut proxied = Response::new(Body::from(bytes));
                    *proxied.status_mut() = status;
                    if let Some(content_type) = content_type {
                        proxied
                            .headers_mut()
                            .insert(header::CONTENT_TYPE, content_type);
                    }
                    proxied
                }
                Err(err) => {
                    tracing::warn!(
                        "Gagal membaca respons AI service ({}), beralih ke fallback Rust.",
                        err
                    );
                    let fallback_req = Request::from_parts(parts, Body::from(body_bytes));
                    next.run(fallback_req).await
                }
            }
        }
        Err(err) => {
            let is_chat_mutation = parts.method == axum::http::Method::POST
                && matches!(parts.uri.path(), "/api/ai/chat" | "/ai/chat");
            if is_chat_mutation && err.is_timeout() {
                tracing::warn!(
                    "AI chat service timeout ({}); menolak fallback agar tidak terjadi pemotongan kuota ganda.",
                    err
                );
                return ai_error(
                    StatusCode::GATEWAY_TIMEOUT,
                    "Layanan AI membutuhkan waktu terlalu lama. Silakan coba lagi sebentar.",
                );
            }
            tracing::warn!(
                "AI service tidak dapat dijangkau ({}), otomatis fallback ke engine internal Rust.",
                err
            );
            let fallback_req = Request::from_parts(parts, Body::from(body_bytes));
            next.run(fallback_req).await
        }
    }
}

#[allow(dead_code)]
pub fn ai_unavailable(message: &str) -> Response {
    ai_error(StatusCode::SERVICE_UNAVAILABLE, message)
}

fn ai_error(status: StatusCode, message: &str) -> Response {
    (
        status,
        Json(ApiResponse::<serde_json::Value> {
            status: "error".to_string(),
            message: message.to_string(),
            data: None,
        }),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::validate_ai_gateway_path;
    use axum::http::StatusCode;

    #[test]
    fn allows_registered_ai_routes_only() {
        for ok_path in [
            "/api/ai/chat",
            "/ai/chat",
            "/api/ai/conversations",
            "/ai/conversations",
            "/api/ai/conversations/42/messages",
            "/ai/conversations/7/messages",
            "/api/ai/forecast/12",
            "/api/ai/forecast/12/products",
            "/api/ai/anomali",
            "/api/ai/anomali/resolve",
            "/api/ai/reallocation",
            "/api/ai/portfolio",
            "/api/ai/what-if",
        ] {
            assert_eq!(validate_ai_gateway_path(ok_path), Ok(()), "path={ok_path}");
        }
    }

    #[test]
    fn blocks_path_traversal_and_unlisted_internal_routes() {
        for bad_path in [
            "/api/ai/../../openapi.json",
            "/api/ai/../docs",
            "/api/ai/%2e%2e/openapi.json",
            "/api/ai/%2E%2E%2Fhealth",
            "/api/ai/chat\\..\\docs",
            "/api/ai//chat",
        ] {
            assert_eq!(
                validate_ai_gateway_path(bad_path),
                Err(StatusCode::BAD_REQUEST),
                "path={bad_path}"
            );
        }

        for unlisted in [
            "/api/ai/docs",
            "/api/ai/openapi.json",
            "/api/ai/health",
            "/api/ai/forecast/abc",
            "/api/ai/conversations/abc/messages",
            "/ai/portfolio",
        ] {
            assert_eq!(
                validate_ai_gateway_path(unlisted),
                Err(StatusCode::NOT_FOUND),
                "path={unlisted}"
            );
        }
    }
}
