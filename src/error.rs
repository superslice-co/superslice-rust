use std::time::Duration;

/// One invalid field reported in an `invalid_request` problem.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct FieldError {
    pub path: String,
    pub message: String,
}

/// The details of an `application/problem+json` response, shared by every API error variant.
#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    /// The stable machine-readable code, such as `not_found`.
    pub code: String,
    pub title: String,
    pub errors: Vec<FieldError>,
    /// Seconds from the `Retry-After` header, when present.
    pub retry_after: Option<Duration>,
    /// The raw response body.
    pub body: String,
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}, HTTP {})", self.title, self.code, self.status)
    }
}

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Problem {
    title: String,
    code: String,
    errors: Vec<FieldError>,
}

/// Every error the library returns. The API variants mirror the error families of the API.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// 401
    #[error("authentication failed: {0}")]
    Authentication(ApiError),
    /// 403
    #[error("permission denied: {0}")]
    Permission(ApiError),
    /// 404
    #[error("not found: {0}")]
    NotFound(ApiError),
    /// 409
    #[error("conflict: {0}")]
    Conflict(ApiError),
    /// 429
    #[error("rate limited: {0}")]
    RateLimit(ApiError),
    /// 400 and 413
    #[error("invalid request: {0}")]
    InvalidRequest(ApiError),
    /// 402
    #[error("plan limit reached: {0}")]
    PlanLimit(ApiError),
    /// 410: the slicer version named, or every version the organisation picked, has retired. Pick a newer version.
    #[error("release retired: {0}")]
    Retired(ApiError),
    /// 5xx
    #[error("server error: {0}")]
    ServerError(ApiError),
    /// Any other non-2xx status.
    #[error("API error: {0}")]
    Api(ApiError),
    /// The request never got an answer.
    #[error("connection error: {0}")]
    Connection(String),
    /// A request or a `wait` ran out of time.
    #[error("timed out: {0}")]
    Timeout(String),
    /// A callback signature did not verify.
    #[error("invalid signature: {0}")]
    Signature(String),
    /// A response could not be parsed.
    #[error("could not parse response: {0}")]
    Decode(String),
    /// The caller passed something unusable, such as a missing API key.
    #[error("{0}")]
    InvalidArgument(String),
    #[error("could not read file: {0}")]
    Io(#[from] std::io::Error),
}

impl Error {
    /// The problem details for API errors.
    pub fn api(&self) -> Option<&ApiError> {
        match self {
            Error::Authentication(e)
            | Error::Permission(e)
            | Error::NotFound(e)
            | Error::Conflict(e)
            | Error::RateLimit(e)
            | Error::InvalidRequest(e)
            | Error::PlanLimit(e)
            | Error::Retired(e)
            | Error::ServerError(e)
            | Error::Api(e) => Some(e),
            _ => None,
        }
    }

    pub fn status(&self) -> Option<u16> {
        self.api().map(|e| e.status)
    }

    pub fn code(&self) -> Option<&str> {
        self.api().map(|e| e.code.as_str())
    }

    pub(crate) fn from_response(status: u16, retry_after: Option<Duration>, body: &[u8]) -> Error {
        let text = String::from_utf8_lossy(body).into_owned();
        let p: Problem = serde_json::from_slice(body).unwrap_or_default();
        let e = ApiError {
            status,
            code: if p.code.is_empty() {
                "unknown".into()
            } else {
                p.code
            },
            title: if p.title.is_empty() {
                format!("HTTP {status}")
            } else {
                p.title
            },
            errors: p.errors,
            retry_after,
            body: text,
        };
        match status {
            400 | 413 => Error::InvalidRequest(e),
            401 => Error::Authentication(e),
            402 => Error::PlanLimit(e),
            403 => Error::Permission(e),
            404 => Error::NotFound(e),
            409 => Error::Conflict(e),
            410 => Error::Retired(e),
            429 => Error::RateLimit(e),
            500..=599 => Error::ServerError(e),
            _ => Error::Api(e),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
