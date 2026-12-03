use crate::error::{Error, Result};
use reqwest::Method;
use serde::de::DeserializeOwned;
use std::sync::Arc;
use std::time::Duration;

const DEFAULT_BASE_URL: &str = "https://api.superslice.co";

/// The Superslice API client. Cheap to clone; clones share one connection pool.
#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

struct Inner {
    http: reqwest::Client,
    base_url: String,
    api_key: String,
    max_retries: u32,
}

/// Builds a [`Client`]. Without `api_key`, `SUPERSLICE_API_KEY` is read from the environment.
#[derive(Debug, Clone)]
pub struct ClientBuilder {
    api_key: Option<String>,
    base_url: String,
    timeout: Duration,
    max_retries: u32,
}

impl ClientBuilder {
    pub fn api_key(mut self, key: impl Into<String>) -> Self {
        self.api_key = Some(key.into());
        self
    }

    pub fn base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = url.into();
        self
    }

    /// Per-request timeout. Default 60 seconds.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Retries after the first attempt. Default 2.
    pub fn max_retries(mut self, n: u32) -> Self {
        self.max_retries = n;
        self
    }

    pub fn build(self) -> Result<Client> {
        let api_key = self
            .api_key
            .or_else(|| std::env::var("SUPERSLICE_API_KEY").ok())
            .filter(|k| !k.is_empty())
            .ok_or_else(|| {
                Error::InvalidArgument(
                    "no API key: pass one to Client::new or set SUPERSLICE_API_KEY".into(),
                )
            })?;
        let http = reqwest::Client::builder()
            .timeout(self.timeout)
            .build()
            .map_err(|e| Error::InvalidArgument(format!("could not build HTTP client: {e}")))?;
        Ok(Client {
            inner: Arc::new(Inner {
                http,
                base_url: self.base_url.trim_end_matches('/').to_string(),
                api_key,
                max_retries: self.max_retries,
            }),
        })
    }
}

pub(crate) struct Part {
    pub name: &'static str,
    pub filename: Option<String>,
    pub data: Vec<u8>,
}

pub(crate) enum Body {
    None,
    Json(Vec<u8>),
    Multipart(Vec<Part>),
}

pub(crate) struct Req {
    pub method: Method,
    pub path: String,
    pub query: Vec<(&'static str, String)>,
    pub body: Body,
    pub idempotency_key: Option<String>,
    /// False for a request a retry could repeat, such as `POST /v1/slices` without a key.
    pub retry: bool,
}

impl Req {
    pub fn new(method: Method, path: impl Into<String>) -> Self {
        Req {
            retry: method != Method::POST,
            method,
            path: path.into(),
            query: Vec::new(),
            body: Body::None,
            idempotency_key: None,
        }
    }

    pub fn json(mut self, body: &impl serde::Serialize) -> Result<Self> {
        let bytes = serde_json::to_vec(body).map_err(|e| Error::InvalidArgument(e.to_string()))?;
        self.body = Body::Json(bytes);
        Ok(self)
    }
}

/// Percent-encodes everything except RFC 3986 unreserved characters, so `@` and `+` survive.
pub(crate) fn enc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_millis(500 * 2u64.pow(attempt))
}

fn transport(e: reqwest::Error) -> Error {
    if e.is_timeout() {
        Error::Timeout(e.to_string())
    } else {
        Error::Connection(e.to_string())
    }
}

impl Client {
    /// A client for `api_key` with default options.
    pub fn new(api_key: impl Into<String>) -> Result<Client> {
        Client::builder().api_key(api_key).build()
    }

    /// A client using `SUPERSLICE_API_KEY`.
    pub fn from_env() -> Result<Client> {
        Client::builder().build()
    }

    pub fn builder() -> ClientBuilder {
        ClientBuilder {
            api_key: None,
            base_url: DEFAULT_BASE_URL.into(),
            timeout: Duration::from_secs(60),
            max_retries: 2,
        }
    }

    pub(crate) async fn send(&self, req: Req) -> Result<Vec<u8>> {
        let i = &self.inner;
        let mut url = format!("{}{}", i.base_url, req.path);
        for (n, (k, v)) in req.query.iter().enumerate() {
            url.push(if n == 0 { '?' } else { '&' });
            url.push_str(&format!("{k}={}", enc(v)));
        }
        let mut attempt = 0;
        loop {
            let mut rb = i
                .http
                .request(req.method.clone(), &url)
                .bearer_auth(&i.api_key)
                .header(
                    reqwest::header::USER_AGENT,
                    concat!("superslice-rust/", env!("CARGO_PKG_VERSION")),
                );
            if let Some(k) = &req.idempotency_key {
                rb = rb.header("Idempotency-Key", k);
            }
            rb = match &req.body {
                Body::None => rb,
                Body::Json(b) => rb
                    .header("Content-Type", "application/json")
                    .body(b.clone()),
                Body::Multipart(parts) => {
                    let mut form = reqwest::multipart::Form::new();
                    for p in parts {
                        let mut part = reqwest::multipart::Part::bytes(p.data.clone());
                        if let Some(f) = &p.filename {
                            part = part
                                .file_name(f.clone())
                                .mime_str("application/octet-stream")
                                .expect("static mime type");
                        }
                        form = form.part(p.name, part);
                    }
                    rb.multipart(form)
                }
            };
            let can_retry = req.retry && attempt < i.max_retries;
            let resp = match rb.send().await {
                Ok(r) => r,
                Err(_) if can_retry => {
                    tokio::time::sleep(backoff(attempt)).await;
                    attempt += 1;
                    continue;
                }
                Err(e) => return Err(transport(e)),
            };
            let status = resp.status();
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<f64>().ok())
                .filter(|s| s.is_finite() && *s >= 0.0)
                .map(Duration::from_secs_f64);
            let bytes = match resp.bytes().await {
                Ok(b) => b,
                Err(_) if can_retry => {
                    tokio::time::sleep(backoff(attempt)).await;
                    attempt += 1;
                    continue;
                }
                Err(e) => return Err(transport(e)),
            };
            if status.is_success() {
                return Ok(bytes.to_vec());
            }
            if can_retry && status.as_u16() == 429 {
                tokio::time::sleep(retry_after.unwrap_or(Duration::from_secs(1))).await;
                attempt += 1;
                continue;
            }
            if can_retry && status.is_server_error() {
                tokio::time::sleep(backoff(attempt)).await;
                attempt += 1;
                continue;
            }
            return Err(Error::from_response(status.as_u16(), retry_after, &bytes));
        }
    }

    pub(crate) async fn request<T: DeserializeOwned>(&self, req: Req) -> Result<T> {
        let bytes = self.send(req).await?;
        serde_json::from_slice(&bytes).map_err(|e| Error::Decode(e.to_string()))
    }
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client")
            .field("base_url", &self.inner.base_url)
            .finish_non_exhaustive()
    }
}
