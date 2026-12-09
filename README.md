<p align="center">
  <a href="https://superslice.co"><img src=".github/banner.png" alt="Superslice for Rust" width="100%"></a>
</p>

<p align="center">
  <a href="https://github.com/superslice-co/superslice-rust/actions/workflows/ci.yml"><img src="https://github.com/superslice-co/superslice-rust/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/Rust-stable-121314" alt="Rust stable">
  <img src="https://img.shields.io/badge/licence-MIT-97d9c2" alt="MIT licence">
</p>

<p align="center">
  <a href="https://docs.superslice.co">Docs</a> ·
  <a href="https://docs.superslice.co/api/post-slices">API reference</a> ·
  <a href="https://app.superslice.co/keys">Get an API key</a> ·
  <a href="https://status.superslice.co">Status</a>
</p>

# Superslice for Rust

Superslice is a slicing API for 3D print quotes: send a model and get print time, filament use and a price from the real Bambu Studio, PrusaSlicer, Creality Print, ElegooSlicer or OrcaSlicer engine.

## Install

```toml
[dependencies]
superslice = { package = "superslice-sdk", version = "1.1" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

The library is async and runs on tokio. It uses rustls, so it needs no system OpenSSL.

## Quickstart

```rust
use superslice::{Client, CreateSlice, Slicer, Upload, WaitOptions};

#[tokio::main]
async fn main() -> superslice::Result<()> {
    let client = Client::new(std::env::var("SUPERSLICE_API_KEY").unwrap())?;

    let params = CreateSlice::new(
        Slicer::BambuStudio,
        "Bambu Lab A1 0.4 nozzle",
        "0.20mm Standard @BBL A1",
        "Bambu PLA Basic @BBL A1",
    )
    .plate_type("Textured PEI Plate")
    .file(Upload::path("cube.stl"));

    let slice = client.slices().create(params).await?;
    let done = client.slices().wait(&slice.id, WaitOptions::default()).await?;

    match done.result {
        Some(result) => {
            println!("print time: {} s", result.print_time_s);
            println!("filament: {} g", result.filament_g);
            if let Some(price) = done.price {
                // Money is an integer in the currency's minor unit.
                println!("price: {} {} (minor units)", price.total_minor, price.currency);
            }
        }
        None => println!("failed: {:?}", done.error),
    }
    Ok(())
}
```

`wait` returns the slice when it is `succeeded` or `failed`. A failed slice is not an `Err`: read `done.error`. It returns `Error::Timeout` if the slice is still running after 10 minutes.

To slice a model you already uploaded, use `.model_id("mdl_...")`. To have the API download one, use `.source_url("https://...", None)`.

Page through slices with `list`, or walk all of them:

```rust
let mut all = client.slices().list_all(Some(100));
while let Some(slice) = all.next().await? {
    println!("{} {:?}", slice.id, slice.status);
}
```

## Catalogue lookup

Preset names come from the catalogue. Release ids contain `@` and `+`; the library encodes them.

```rust
let engines = client.engines().list().await?;
let release = &engines[0].id;
let printers = client.engines().printers(release).await?;
let printer = &printers[0].name;
let processes = client.engines().processes(release, printer).await?;
let filaments = client.engines().filaments(release, printer).await?;
let plates = client.engines().plate_types(release, printer).await?;
```

`client.engines().list_all()` also returns retired releases, with their dates and the vendor's change notes. A slice's `engine_release` also accepts a bare slicer version such as `"02.09.02.62"`.

To choose slicer versions, list them and give each a preset version, or `latest` to follow new ones:

```rust
use superslice::{Slicer, SlicerUpdate, SlicerVersionChoice};

let pick = SlicerUpdate::Pick {
    versions: vec![
        SlicerVersionChoice { app_version: "02.09.01.70".into(), presets: Some("latest".into()) },
        SlicerVersionChoice { app_version: "02.08.00.67".into(), presets: Some("02.08.00.60".into()) },
    ],
};
client.slicers().update(Slicer::BambuStudio, &pick).await?;
```

## Idempotency

Pass an idempotency key to make a slice safe to repeat. Repeating an idempotency key returns the same slice, and the library only retries a `POST /v1/slices` when a key is set.

```rust
let params = params.idempotency_key("order-1042-line-1");
let slice = client.slices().create(params).await?;
```

Use one key per quote request, such as the order id plus the line item id, or a UUID you save with the line. A second file in the same order, or a shopper who changes the file or settings, needs a new key. The same key with a different file or settings returns `Error::Conflict` (`idempotency_conflict`).

## Errors

Every method returns `superslice::Result<T>`. The `Error` enum has one variant per error family, each carrying an `ApiError` with `status`, `code`, `title`, `errors`, `retry_after` and the raw `body`:

| Variant | Status |
|---|---|
| `Authentication` | 401 |
| `PlanLimit` | 402 |
| `Permission` | 403 |
| `NotFound` | 404 |
| `Conflict` | 409 |
| `Retired` | 410 |
| `RateLimit` | 429 |
| `InvalidRequest` | 400, 413 |
| `ServerError` | 5xx |
| `Api` | any other status |
| `Connection`, `Timeout` | transport problems, and `wait` running out |

```rust
match client.slices().get("job_missing").await {
    Err(superslice::Error::NotFound(e)) => println!("no such slice: {}", e.code),
    Err(other) => return Err(other),
    Ok(slice) => println!("{}", slice.id),
}
```

`Error::status()`, `Error::code()` and `Error::api()` read the details without matching. `Error` is `#[non_exhaustive]`, so keep a catch-all arm.

## Retries

Each request is retried up to `max_retries` times (default 2). On 429 the library waits `Retry-After` seconds (1 second if absent). On 5xx and network errors it waits 0.5 s, then 1 s, then 2 s. `GET`, `PUT`, `PATCH` and `DELETE` retry freely. `POST /v1/slices` retries only with an idempotency key.

## Callbacks

The library calls them webhooks, so the code is in the `webhooks` module.

Verify the raw request bytes before parsing them:

```rust
use superslice::webhooks;

let event = webhooks::verify(&secret, signature_header, raw_body)?;
if event.event == "slice.completed" {
    let slice = event.slice().unwrap();
    println!("{} s", slice.result.unwrap().print_time_s);
}
```

`verify` checks the HMAC-SHA256 of `{t}.{body}` in constant time, accepts any matching `v1` value, and rejects a timestamp more than 5 minutes from now. `verify_with_tolerance` takes another tolerance. A bad signature returns `Error::Signature`. An event can arrive twice, so store `event.event_id`.

## Configuration

```rust
use std::time::Duration;

let client = superslice::Client::builder()
    .api_key("sk_...")                       // default: SUPERSLICE_API_KEY
    .base_url("https://api.superslice.co")   // default
    .timeout(Duration::from_secs(60))        // default
    .max_retries(2)                          // default
    .build()?;
```

`Client::from_env()` reads `SUPERSLICE_API_KEY`. A missing key fails at construction. Response types ignore unknown fields and have an `Unknown` variant on every enum, so new API values do not break parsing.

Other resources: `models()`, `presets()`, `pricing()` and `slicers()`. See the docs for their fields.

## Tests

```
cargo test
```

The live smoke test in `tests/live.rs` runs only when `SUPERSLICE_API_KEY` and `SUPERSLICE_BASE_URL` are set.

## Links

- Docs: https://docs.superslice.co
- API reference: https://docs.superslice.co/api/post-slices
- Status: https://status.superslice.co
- Support: hello@superslice.co
