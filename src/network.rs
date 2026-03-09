//! Networking layer.
//!
//! Fetches resources over HTTP/HTTPS.  All I/O is off the main
//! thread — callers receive results through an `mpsc` channel so
//! the UI never blocks.

use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::config::NetworkConfig;

// ── Types ───────────────────────────────────────────────────────────

/// Successful fetch result.
#[derive(Debug, Clone)]
pub struct FetchResult {
    /// Final URL after redirects.
    pub url: String,
    /// HTTP status code.
    pub status: u16,
    /// Value of the `Content-Type` header.
    pub content_type: String,
    /// Response body as UTF-8 text.
    pub body: String,
}

/// Everything that can go wrong during a fetch.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),
    #[error("connection failed: {0}")]
    Connection(String),
    #[error("HTTP {status}: {url}")]
    Status { status: u16, url: String },
    #[error("body decode: {0}")]
    Decode(String),
}

// ── Public API ──────────────────────────────────────────────────────

/// Spawn a background thread that fetches `url` and sends the result
/// through `tx`.  The caller can poll the `Receiver` on each frame.
pub fn fetch_url(
    url: String,
    net_cfg: NetworkConfig,
    tx: mpsc::Sender<Result<FetchResult, FetchError>>,
) {
    thread::spawn(move || {
        let result = fetch_url_blocking_with(&url, &net_cfg);
        // Receiver may have been dropped (tab closed) — that's fine.
        let _ = tx.send(result);
    });
}

/// Convenience wrapper that uses sensible defaults.
pub fn fetch_url_blocking(url: &str) -> Result<FetchResult, FetchError> {
    fetch_url_blocking_with(url, &NetworkConfig::default())
}

/// Blocking fetch driven by a [`NetworkConfig`].
pub fn fetch_url_blocking_with(
    raw_url: &str,
    cfg: &NetworkConfig,
) -> Result<FetchResult, FetchError> {
    let url = normalise_url(raw_url)?;
    log::info!("GET {url}");

    let client = reqwest::blocking::Client::builder()
        .user_agent(&cfg.user_agent)
        .timeout(Duration::from_secs(cfg.timeout_secs))
        .redirect(reqwest::redirect::Policy::limited(cfg.max_redirects))
        .build()
        .map_err(|e| FetchError::Connection(e.to_string()))?;

    let resp = client
        .get(&url)
        .send()
        .map_err(|e| FetchError::Connection(e.to_string()))?;

    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/html")
        .to_string();

    if status >= 400 {
        return Err(FetchError::Status { status, url });
    }

    let body = resp.text().map_err(|e| FetchError::Decode(e.to_string()))?;

    log::debug!("{status} {url} ({} bytes)", body.len());

    Ok(FetchResult { url, status, content_type, body })
}

// ── Helpers ─────────────────────────────────────────────────────────

/// Ensure the URL has a scheme; default to `https://`.
fn normalise_url(raw: &str) -> Result<String, FetchError> {
    let with_scheme = if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };

    url::Url::parse(&with_scheme)
        .map(|u| u.to_string())
        .map_err(|e| FetchError::InvalidUrl(format!("{raw}: {e}")))
}

/// Resolve a (possibly relative) `href` against a `base` URL.
///
/// Returns the resolved absolute URL string, or `href` unchanged if
/// resolution fails.
pub fn resolve_url(base: &str, href: &str) -> String {
    if href.is_empty() || href.starts_with('#') {
        return base.to_string();
    }
    // Already absolute.
    if href.starts_with("http://") || href.starts_with("https://") {
        return href.to_string();
    }
    match url::Url::parse(base) {
        Ok(base_url) => match base_url.join(href) {
            Ok(resolved) => resolved.to_string(),
            Err(_) => href.to_string(),
        },
        Err(_) => href.to_string(),
    }
}

// ── Tests ───────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_adds_scheme() {
        assert_eq!(
            normalise_url("example.com").unwrap(),
            "https://example.com/"
        );
    }

    #[test]
    fn normalise_preserves_existing_scheme() {
        assert_eq!(
            normalise_url("http://example.com").unwrap(),
            "http://example.com/"
        );
    }

    #[test]
    fn normalise_rejects_garbage() {
        assert!(normalise_url("://").is_err());
    }

    #[test]
    fn resolve_absolute_url() {
        assert_eq!(
            resolve_url("https://example.com/page", "https://other.com/foo"),
            "https://other.com/foo"
        );
    }

    #[test]
    fn resolve_relative_url() {
        assert_eq!(
            resolve_url("https://example.com/dir/page", "other"),
            "https://example.com/dir/other"
        );
    }

    #[test]
    fn resolve_root_relative() {
        assert_eq!(
            resolve_url("https://example.com/dir/page", "/root"),
            "https://example.com/root"
        );
    }
}
