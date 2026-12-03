//! Live smoke test. Runs only when SUPERSLICE_API_KEY and SUPERSLICE_BASE_URL are set.
use std::time::Duration;
use superslice::*;

#[tokio::test]
async fn live_smoke() {
    let (Ok(key), Ok(base)) = (
        std::env::var("SUPERSLICE_API_KEY"),
        std::env::var("SUPERSLICE_BASE_URL"),
    ) else {
        eprintln!("skipping live smoke: SUPERSLICE_API_KEY / SUPERSLICE_BASE_URL not set");
        return;
    };
    let c = Client::builder()
        .api_key(key)
        .base_url(base)
        .timeout(Duration::from_secs(30))
        .build()
        .unwrap();

    let engines = c.engines().list().await.unwrap();
    assert!(!engines.is_empty());
    let engine = engines
        .iter()
        .find(|e| e.slicer == Slicer::BambuStudio && e.status == EngineStatus::Active)
        .expect("an active bambu-studio release");

    let printers = c.engines().printers(&engine.id).await.unwrap();
    let printer = printers
        .iter()
        .find(|p| {
            p.default_process.is_some() && p.default_filament.is_some() && p.unsupported.is_none()
        })
        .expect("a printer with defaults");

    c.slices()
        .list(ListParams {
            limit: Some(5),
            cursor: None,
        })
        .await
        .unwrap();

    let missing = c.slices().get("job_does_not_exist").await.unwrap_err();
    assert!(matches!(missing, Error::NotFound(_)), "{missing:?}");

    let mut params = CreateSlice::new(
        Slicer::BambuStudio,
        printer.name.as_str(),
        printer.default_process.clone().unwrap(),
        printer.default_filament.clone().unwrap(),
    )
    .file(Upload::path(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/cube.stl"
    )));
    if let Some(pt) = printer.plate_types.as_ref().and_then(|p| p.first()) {
        params = params.plate_type(pt.as_str());
    }
    let created = c.slices().create(params).await.unwrap();
    assert!(!created.id.is_empty());
    let got = c.slices().get(&created.id).await.unwrap();
    assert_eq!(got.id, created.id);
    println!("created {} status {:?}", got.id, got.status);
}
