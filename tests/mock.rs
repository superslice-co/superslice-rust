use serde_json::{json, Value};
use std::time::{Duration, Instant};
use superslice::*;
use wiremock::matchers::{body_json, header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn client(s: &MockServer) -> Client {
    Client::builder()
        .api_key("sk_test")
        .base_url(s.uri())
        .build()
        .unwrap()
}

fn slice_json(id: &str, status: &str) -> Value {
    json!({
        "id": id, "status": status,
        "model": {"id": "mdl_1", "filename": "cube.stl", "bytes": 1207},
        "engine": {"release": "bambu-studio@1+2", "slicer": "bambu-studio", "version": "1", "profiles": "2"},
        "preset": {"printer": "P", "process": "Q", "filament": "F", "plate": null},
        "overrides": {}, "result": null, "error": null, "price": null,
        "settings_source": null, "paired_slice": null, "metadata": null,
        "created_at": "2026-12-03T10:00:00Z", "finished_at": null
    })
}

fn params() -> CreateSlice {
    CreateSlice::new(Slicer::BambuStudio, "P", "Q", "F")
}

fn problem(status: u16, code: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_raw(
        json!({"type": "t", "title": "boom", "status": status, "code": code,
                   "errors": [{"path": "printer", "message": "bad"}]})
        .to_string(),
        "application/problem+json",
    )
}

#[tokio::test]
async fn sends_auth_and_user_agent() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/slices/job_1"))
        .and(header("authorization", "Bearer sk_test"))
        .and(header(
            "user-agent",
            concat!("superslice-rust/", env!("CARGO_PKG_VERSION")),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(slice_json("job_1", "queued")))
        .expect(1)
        .mount(&s)
        .await;
    let got = client(&s).slices().get("job_1").await.unwrap();
    assert_eq!(got.status, SliceStatus::Queued);
    assert_eq!(got.model.bytes, Some(1207));
}

#[tokio::test]
async fn multipart_create_has_file_and_request_parts() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/slices"))
        .and(header("idempotency-key", "k1"))
        .respond_with(ResponseTemplate::new(202).set_body_json(slice_json("job_1", "queued")))
        .mount(&s)
        .await;
    let p = params()
        .file(Upload::bytes("cube.stl", b"solid cube".to_vec()))
        .plate_type("Textured PEI Plate")
        .idempotency_key("k1");
    client(&s).slices().create(p).await.unwrap();
    let r = &s.received_requests().await.unwrap()[0];
    let ct = r.headers.get("content-type").unwrap().to_str().unwrap();
    assert!(ct.starts_with("multipart/form-data; boundary="));
    let body = String::from_utf8_lossy(&r.body).into_owned();
    assert!(body.contains("name=\"file\"; filename=\"cube.stl\""));
    assert!(body.contains("solid cube"));
    assert!(body.contains("name=\"request\""));
    let start = body.find("{\"slicer\"").unwrap();
    let end = body[start..].find('}').unwrap() + start + 1;
    let req: Value = serde_json::from_str(&body[start..end]).unwrap();
    assert_eq!(
        req,
        json!({"slicer": "bambu-studio", "printer": "P", "process": "Q", "filament": "F",
               "plate_type": "Textured PEI Plate"})
    );
    assert!(req.get("model").is_none());
}

#[tokio::test]
async fn json_create_with_model_id_and_preset_id() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/slices"))
        .and(header("content-type", "application/json"))
        .and(body_json(json!({
            "slicer": "prusa-slicer", "printer": {"preset_id": "pst_1"}, "process": "Q",
            "filament": "F", "model": {"id": "mdl_9"}
        })))
        .respond_with(ResponseTemplate::new(202).set_body_json(slice_json("job_2", "queued")))
        .expect(1)
        .mount(&s)
        .await;
    let p =
        CreateSlice::new(Slicer::PrusaSlicer, PresetRef::id("pst_1"), "Q", "F").model_id("mdl_9");
    client(&s).slices().create(p).await.unwrap();
}

#[tokio::test]
async fn json_create_with_source_url() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .and(body_json(json!({
            "slicer": "bambu-studio", "printer": "P", "process": "Q", "filament": "F",
            "model": {"source_url": "https://x.test/a", "filename": "a.stl"}
        })))
        .respond_with(
            ResponseTemplate::new(202).set_body_json(slice_json("job_3", "awaiting_model")),
        )
        .expect(1)
        .mount(&s)
        .await;
    let p = params().source_url("https://x.test/a", Some("a.stl".into()));
    let got = client(&s).slices().create(p).await.unwrap();
    assert_eq!(got.status, SliceStatus::AwaitingModel);
}

#[tokio::test]
async fn create_needs_exactly_one_model_source() {
    let s = MockServer::start().await;
    let c = client(&s);
    assert!(matches!(
        c.slices().create(params()).await,
        Err(Error::InvalidArgument(_))
    ));
    let both = params()
        .model_id("m")
        .file(Upload::bytes("a.stl", b"x".to_vec()));
    assert!(matches!(
        c.slices().create(both).await,
        Err(Error::InvalidArgument(_))
    ));
    assert!(s.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn release_with_at_and_plus_is_url_encoded() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": [{"name": "A1"}]})))
        .mount(&s)
        .await;
    let c = client(&s);
    let rel = "bambu-studio@02.09.01.70+02.09.00.74";
    c.engines().printers(rel).await.unwrap();
    let got = c.engines().processes(rel, "Bambu Lab A1 0.4 nozzle").await;
    assert!(got.is_ok());
    let reqs = s.received_requests().await.unwrap();
    assert_eq!(
        reqs[0].url.path(),
        "/v1/engines/bambu-studio%4002.09.01.70%2B02.09.00.74/printers"
    );
    assert_eq!(
        reqs[1].url.query(),
        Some("printer=Bambu%20Lab%20A1%200.4%20nozzle")
    );
}

#[tokio::test]
async fn maps_every_error_family() {
    let cases: [(u16, &str); 10] = [
        (401, "auth"),
        (403, "perm"),
        (404, "nf"),
        (409, "conf"),
        (429, "rate"),
        (400, "inv"),
        (413, "inv"),
        (402, "plan"),
        (410, "retired"),
        (503, "srv"),
    ];
    for (status, _) in cases {
        let s = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(problem(status, "some_code"))
            .mount(&s)
            .await;
        let c = Client::builder()
            .api_key("k")
            .base_url(s.uri())
            .max_retries(0)
            .build()
            .unwrap();
        let e = c.slices().get("x").await.unwrap_err();
        let ok = matches!(
            (&e, status),
            (Error::Authentication(_), 401)
                | (Error::Permission(_), 403)
                | (Error::NotFound(_), 404)
                | (Error::Conflict(_), 409)
                | (Error::RateLimit(_), 429)
                | (Error::InvalidRequest(_), 400 | 413)
                | (Error::PlanLimit(_), 402)
                | (Error::Retired(_), 410)
                | (Error::ServerError(_), 503)
        );
        assert!(ok, "status {status} mapped to {e:?}");
        let api = e.api().unwrap();
        assert_eq!(api.status, status);
        assert_eq!(api.code, "some_code");
        assert_eq!(api.title, "boom");
        assert_eq!(api.errors[0].path, "printer");
        assert!(api.body.contains("some_code"));
    }
}

#[tokio::test]
async fn other_status_and_non_json_body_still_error() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(418).set_body_string("tea"))
        .mount(&s)
        .await;
    let e = client(&s).slices().get("x").await.unwrap_err();
    assert!(matches!(e, Error::Api(_)));
    assert_eq!(e.status(), Some(418));
}

#[tokio::test]
async fn retries_429_after_retry_after() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(problem(429, "rate_limited").insert_header("Retry-After", "1"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(slice_json("job_1", "queued")))
        .mount(&s)
        .await;
    let t = Instant::now();
    client(&s).slices().get("job_1").await.unwrap();
    assert!(t.elapsed() >= Duration::from_secs(1));
    assert_eq!(s.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn rate_limit_error_carries_retry_after_when_retries_run_out() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(problem(429, "rate_limited").insert_header("Retry-After", "7"))
        .mount(&s)
        .await;
    let c = Client::builder()
        .api_key("k")
        .base_url(s.uri())
        .max_retries(0)
        .build()
        .unwrap();
    let e = c.slices().get("x").await.unwrap_err();
    assert_eq!(e.api().unwrap().retry_after, Some(Duration::from_secs(7)));
}

#[tokio::test]
async fn retries_5xx_with_backoff_then_gives_up() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(problem(500, "internal_error"))
        .mount(&s)
        .await;
    let t = Instant::now();
    let e = client(&s).slices().get("x").await.unwrap_err();
    assert!(matches!(e, Error::ServerError(_)));
    assert_eq!(s.received_requests().await.unwrap().len(), 3);
    assert!(t.elapsed() >= Duration::from_millis(1500));
}

#[tokio::test]
async fn post_slices_is_not_retried_without_idempotency_key() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(problem(500, "internal_error"))
        .mount(&s)
        .await;
    let p = params().model_id("mdl_1");
    assert!(client(&s).slices().create(p).await.is_err());
    assert_eq!(s.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn post_presets_is_not_retried() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(problem(500, "internal_error"))
        .mount(&s)
        .await;
    let file = superslice::Upload::bytes("a.json", b"{}".to_vec());
    assert!(client(&s).presets().create(file, None).await.is_err());
    assert_eq!(s.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn post_slices_is_retried_with_idempotency_key() {
    let s = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(problem(429, "rate_limited").insert_header("Retry-After", "0"))
        .up_to_n_times(1)
        .mount(&s)
        .await;
    Mock::given(method("POST"))
        .and(header("idempotency-key", "abc"))
        .respond_with(ResponseTemplate::new(202).set_body_json(slice_json("job_1", "queued")))
        .mount(&s)
        .await;
    let p = params().model_id("mdl_1").idempotency_key("abc");
    client(&s).slices().create(p).await.unwrap();
    assert_eq!(s.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn connection_error_is_reported() {
    // Nothing listens on port 1.
    let c = Client::builder()
        .api_key("k")
        .base_url("http://127.0.0.1:1")
        .max_retries(0)
        .build()
        .unwrap();
    assert!(matches!(
        c.slices().get("x").await,
        Err(Error::Connection(_))
    ));
}

#[tokio::test]
async fn list_and_auto_pagination() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/v1/slices"))
        .and(query_param("limit", "2"))
        .and(query_param("cursor", "c1"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"data": [slice_json("job_3", "queued")], "next_cursor": null}),
            ),
        )
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/slices"))
        .and(query_param("limit", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [slice_json("job_1", "queued"), slice_json("job_2", "queued")],
            "next_cursor": "c1"
        })))
        .mount(&s)
        .await;
    let c = client(&s);
    let page = c
        .slices()
        .list(ListParams {
            limit: Some(2),
            cursor: None,
        })
        .await
        .unwrap();
    assert_eq!(page.next_cursor.as_deref(), Some("c1"));
    let mut ids = vec![];
    let mut it = c.slices().list_all(Some(2));
    while let Some(sl) = it.next().await.unwrap() {
        ids.push(sl.id);
    }
    assert_eq!(ids, ["job_1", "job_2", "job_3"]);
}

#[tokio::test]
async fn wait_polls_until_done_and_does_not_throw_on_failed() {
    let s = MockServer::start().await;
    for (status, n) in [("queued", 1), ("processing", 1)] {
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(slice_json("job_1", status)))
            .up_to_n_times(n)
            .mount(&s)
            .await;
    }
    let mut failed = slice_json("job_1", "failed");
    failed["error"] = json!({"code": "model_unreadable", "message": "no"});
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(failed))
        .mount(&s)
        .await;
    let opts = WaitOptions {
        interval: Duration::from_millis(10),
        timeout: Duration::from_secs(5),
    };
    let done = client(&s).slices().wait("job_1", opts).await.unwrap();
    assert_eq!(done.status, SliceStatus::Failed);
    assert_eq!(done.error.unwrap().code, "model_unreadable");
    assert_eq!(s.received_requests().await.unwrap().len(), 3);
}

#[tokio::test]
async fn wait_times_out() {
    let s = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(slice_json("job_1", "queued")))
        .mount(&s)
        .await;
    let opts = WaitOptions {
        interval: Duration::from_millis(20),
        timeout: Duration::from_millis(100),
    };
    let e = client(&s).slices().wait("job_1", opts).await.unwrap_err();
    assert!(matches!(e, Error::Timeout(_)));
}

#[tokio::test]
async fn unknown_fields_and_values_do_not_break_parsing() {
    let s = MockServer::start().await;
    let mut j = slice_json("job_1", "brand_new_status");
    j["something_new"] = json!({"a": 1});
    j["engine"]["slicer"] = json!("future-slicer");
    j["price"] = json!({"currency": "USD", "total_minor": 1250, "minimum_adjustment_minor": 0,
        "lines": [{"name": "Filament", "basis": "gram", "amount": "0.05", "amount_minor": 40, "extra": 1}]});
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_json(j))
        .mount(&s)
        .await;
    let got = client(&s).slices().get("job_1").await.unwrap();
    assert_eq!(got.status, SliceStatus::Unknown);
    assert_eq!(got.engine.slicer, Slicer::Unknown);
    assert_eq!(got.price.unwrap().total_minor, 1250);
}

#[tokio::test]
async fn models_presets_pricing_slicers() {
    let s = MockServer::start().await;
    let model = json!({"id": "mdl_1", "status": "deleted", "filename": "a.stl", "format": "stl",
        "bytes": null, "sha256": null, "source_url": null, "error": null,
        "created_at": "x", "expires_at": null});
    Mock::given(method("DELETE"))
        .and(path("/v1/models/mdl_1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(model))
        .mount(&s)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/v1/presets/pst_1"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&s)
        .await;
    Mock::given(method("PATCH"))
        .and(path("/v1/presets/pst_1"))
        .and(body_json(json!({"name": "New"})))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"id": "pst_1", "name": "New", "kind": "filament"})),
        )
        .mount(&s)
        .await;
    Mock::given(method("GET"))
        .and(path("/v1/pricing"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": null})))
        .mount(&s)
        .await;
    Mock::given(method("PUT"))
        .and(path("/v1/pricing"))
        .and(body_json(json!({
            "enabled": true, "currency": "USD", "minimum": "5.00",
            "lines": [{"name": "Filament", "basis": "gram", "amount": "0.05", "variations": []}]
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {
        "enabled": true, "currency": "USD", "minimum": "5.00", "lines": [], "updated_at": "x"}})))
        .mount(&s)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/v1/pricing"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&s)
        .await;
    Mock::given(method("PUT")).and(path("/v1/slicers/bambu-studio"))
        .and(body_json(json!({"mode": "pick", "versions": [{"app_version": "02.09.01.70", "presets": "latest"}]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "slicer": "bambu-studio", "mode": "pick", "engine_releases": ["r1"], "default_engine_release": "r1",
            "versions": [{"app_version": "02.09.01.70", "presets": "latest", "engine_release": "r1"}]})))
        .mount(&s).await;
    Mock::given(method("POST"))
        .and(path("/v1/presets"))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({"data": [{"id": "pst_1"}]})))
        .mount(&s)
        .await;

    let c = client(&s);
    assert_eq!(
        c.models().delete("mdl_1").await.unwrap().status,
        ModelStatus::Deleted
    );
    c.presets().delete("pst_1").await.unwrap();
    assert_eq!(
        c.presets().update("pst_1", "New").await.unwrap().name,
        "New"
    );
    assert!(c.pricing().get().await.unwrap().is_none());
    let rules = PutPricing {
        enabled: true,
        currency: "USD".into(),
        minimum: "5.00".into(),
        lines: vec![PricingLineInput {
            name: "Filament".into(),
            basis: Basis::Gram,
            amount: "0.05".into(),
            variations: vec![],
        }],
    };
    assert_eq!(c.pricing().set(&rules).await.unwrap().currency, "USD");
    c.pricing().delete().await.unwrap();
    let up = SlicerUpdate::Pick {
        versions: vec![SlicerVersionChoice {
            app_version: "02.09.01.70".into(),
            presets: Some("latest".into()),
        }],
    };
    assert_eq!(
        c.slicers()
            .update(Slicer::BambuStudio, &up)
            .await
            .unwrap()
            .mode,
        SlicerMode::Pick
    );
    let made = c
        .presets()
        .create(
            Upload::bytes("p.json", b"{}".to_vec()),
            Some(Slicer::BambuStudio),
        )
        .await
        .unwrap();
    assert_eq!(made[0].id, "pst_1");
    let reqs = s.received_requests().await.unwrap();
    let last = String::from_utf8_lossy(&reqs.last().unwrap().body).into_owned();
    assert!(last.contains("name=\"slicer\"") && last.contains("bambu-studio"));
}

#[tokio::test]
async fn missing_api_key_fails_at_construction() {
    std::env::remove_var("SUPERSLICE_API_KEY");
    assert!(matches!(Client::from_env(), Err(Error::InvalidArgument(_))));
    assert!(Client::new("").is_err());
    assert!(Client::new("k").is_ok());
}

#[test]
fn webhooks_verify_public_api() {
    use hmac::{Hmac, Mac};
    let body = br#"{"event":"slice.completed","event_id":"evt_1","created_at":"x","data":{"id":"job_1","status":"succeeded"}}"#;
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"whsec_x").unwrap();
    mac.update(format!("{t}.").as_bytes());
    mac.update(body);
    let sig = hex::encode(mac.finalize().into_bytes());
    let ev = webhooks::verify("whsec_x", &format!("t={t},v1={sig}"), body).unwrap();
    assert_eq!(ev.event, "slice.completed");
    assert_eq!(ev.slice().unwrap().id, "job_1");
    assert!(matches!(
        webhooks::verify("nope", &format!("t={t},v1={sig}"), body),
        Err(Error::Signature(_))
    ));
}

#[test]
fn variations_send_only_their_kinds_fields() {
    let supports = VariationInput {
        kind: VariationKind::Supports,
        value: Some("on".into()),
        amount: "0.3".into(),
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&supports).unwrap(),
        json!({"kind": "supports", "value": "on", "amount": "0.3"})
    );
    let preset = VariationInput {
        kind: VariationKind::Process,
        slicer: Some(Slicer::BambuStudio),
        preset: Some("0.12mm Fine".into()),
        amount: "2".into(),
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&preset).unwrap(),
        json!({"kind": "process", "slicer": "bambu-studio", "preset": "0.12mm Fine", "amount": "2"})
    );
}
