//! Verify the `Superslice-Signature` header of a callback.

use crate::error::{Error, Result};
use hmac::{Hmac, Mac};
use serde::Deserialize;
use serde_json::Value;
use sha2::Sha256;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A callback event.
#[derive(Debug, Clone, Deserialize)]
#[non_exhaustive]
pub struct Event {
    /// `slice.completed`, `slice.failed` or `test`.
    pub event: String,
    /// Unique per event. The same event can be delivered twice, so ignore ids you have seen.
    pub event_id: String,
    pub created_at: String,
    /// For slice events, the same object `slices().get` returns.
    pub data: Value,
}

impl Event {
    /// The slice carried by a `slice.completed` or `slice.failed` event.
    pub fn slice(&self) -> Option<crate::types::Slice> {
        serde_json::from_value(self.data.clone()).ok()
    }
}

/// Verifies `raw_body` (the exact bytes received) against the signature header with the
/// default 5 minute tolerance, and returns the parsed event.
pub fn verify(secret: &str, signature_header: &str, raw_body: &[u8]) -> Result<Event> {
    verify_with_tolerance(secret, signature_header, raw_body, Duration::from_secs(300))
}

pub fn verify_with_tolerance(
    secret: &str,
    signature_header: &str,
    raw_body: &[u8],
    tolerance: Duration,
) -> Result<Event> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    verify_at(secret, signature_header, raw_body, tolerance, now)
}

fn verify_at(
    secret: &str,
    header: &str,
    raw_body: &[u8],
    tolerance: Duration,
    now: u64,
) -> Result<Event> {
    let bad = |m: &str| Error::Signature(m.to_string());
    let mut t: Option<u64> = None;
    let mut signatures: Vec<&str> = Vec::new();
    for part in header.split(',') {
        let Some((key, value)) = part.trim().split_once('=') else {
            continue;
        };
        if key == "t" && !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
            t = value.parse().ok();
        }
        if key == "v1" && !value.is_empty() {
            signatures.push(value);
        }
    }
    let t = t.ok_or_else(|| bad("missing timestamp"))?;
    if signatures.is_empty() {
        return Err(bad("missing v1 signature"));
    }
    if now.abs_diff(t) > tolerance.as_secs() {
        return Err(bad("timestamp outside tolerance"));
    }
    let matches = signatures.iter().any(|s| {
        let Ok(given) = hex::decode(s) else {
            return false;
        };
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
        mac.update(format!("{t}.").as_bytes());
        mac.update(raw_body);
        mac.verify_slice(&given).is_ok()
    });
    if !matches {
        return Err(bad("signature mismatch"));
    }
    serde_json::from_slice(raw_body).map_err(|e| Error::Decode(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sign(secret: &str, t: u64, body: &[u8]) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
        mac.update(format!("{t}.").as_bytes());
        mac.update(body);
        hex::encode(mac.finalize().into_bytes())
    }

    const BODY: &[u8] = br#"{"event":"test","event_id":"evt_1","created_at":"x","data":{}}"#;
    const TOL: Duration = Duration::from_secs(300);

    #[test]
    fn accepts_valid_and_any_matching_v1() {
        let h = format!("t=1000,v1={}", sign("s", 1000, BODY));
        assert_eq!(
            verify_at("s", &h, BODY, TOL, 1000).unwrap().event_id,
            "evt_1"
        );
        let h = format!("t=1000,v1={},v1={}", "00".repeat(32), sign("s", 1000, BODY));
        assert!(verify_at("s", &h, BODY, TOL, 1100).is_ok());
    }

    #[test]
    fn rejects_tampered_wrong_secret_old_and_malformed() {
        let h = format!("t=1000,v1={}", sign("s", 1000, BODY));
        assert!(verify_at("s", &h, b"{}", TOL, 1000).is_err());
        assert!(verify_at("other", &h, BODY, TOL, 1000).is_err());
        assert!(verify_at("s", &h, BODY, TOL, 1301).is_err());
        assert!(verify_at("s", &h, BODY, TOL, 700).is_ok());
        assert!(verify_at("s", &h, BODY, TOL, 699).is_err());
        assert!(verify_at("s", "", BODY, TOL, 1000).is_err());
        assert!(verify_at("s", "t=1000", BODY, TOL, 1000).is_err());
    }
}
