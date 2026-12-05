use crate::client::{enc, Body, Client, Part, Req};
use crate::error::{Error, Result};
use crate::types::*;
use reqwest::Method;
use serde::Deserialize;
use serde_json::json;
use std::collections::VecDeque;
use std::time::Duration;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Data<T> {
    data: T,
}

impl Client {
    pub fn slices(&self) -> Slices<'_> {
        Slices(self)
    }
    pub fn models(&self) -> Models<'_> {
        Models(self)
    }
    pub fn engines(&self) -> Engines<'_> {
        Engines(self)
    }
    pub fn presets(&self) -> Presets<'_> {
        Presets(self)
    }
    pub fn pricing(&self) -> Pricing<'_> {
        Pricing(self)
    }
    pub fn slicers(&self) -> Slicers<'_> {
        Slicers(self)
    }
}

#[derive(Clone, Copy)]
pub struct Slices<'a>(&'a Client);

/// Options for [`Slices::wait`].
#[derive(Debug, Clone)]
pub struct WaitOptions {
    /// Time between polls. Default 2 seconds.
    pub interval: Duration,
    /// Give up with [`Error::Timeout`] after this long. Default 10 minutes.
    pub timeout: Duration,
}

impl Default for WaitOptions {
    fn default() -> Self {
        WaitOptions {
            interval: Duration::from_secs(2),
            timeout: Duration::from_secs(600),
        }
    }
}

impl<'a> Slices<'a> {
    /// Queue a slice. With a file the request is multipart, otherwise JSON with `model`.
    /// The request is retried only when `idempotency_key` is set.
    pub async fn create(&self, mut params: CreateSlice) -> Result<Slice> {
        let mut req = Req::new(Method::POST, "/v1/slices");
        req.retry = params.idempotency_key.is_some();
        req.idempotency_key = params.idempotency_key.take();
        match params.file.take() {
            Some(file) => {
                if params.model.is_some() {
                    return Err(Error::InvalidArgument(
                        "give either a file or a model, not both".into(),
                    ));
                }
                let (filename, data) = file.read().await?;
                let settings = serde_json::to_vec(&params)
                    .map_err(|e| Error::InvalidArgument(e.to_string()))?;
                req.body = Body::Multipart(vec![
                    Part {
                        name: "file",
                        filename: Some(filename),
                        data,
                    },
                    Part {
                        name: "request",
                        filename: None,
                        data: settings,
                    },
                ]);
            }
            None => {
                if params.model.is_none() {
                    return Err(Error::InvalidArgument(
                        "give a file, a model id or a source_url".into(),
                    ));
                }
                req = req.json(&params)?;
            }
        }
        self.0.request(req).await
    }

    pub async fn get(&self, id: &str) -> Result<Slice> {
        self.0
            .request(Req::new(Method::GET, format!("/v1/slices/{}", enc(id))))
            .await
    }

    pub async fn list(&self, params: ListParams) -> Result<Page<Slice>> {
        let mut req = Req::new(Method::GET, "/v1/slices");
        if let Some(l) = params.limit {
            req.query.push(("limit", l.to_string()));
        }
        if let Some(c) = params.cursor {
            req.query.push(("cursor", c));
        }
        self.0.request(req).await
    }

    /// Every slice, newest first, fetching pages as needed. Call `next` until it returns `None`.
    pub fn list_all(self, limit: Option<u32>) -> SlicePager<'a> {
        SlicePager {
            slices: self,
            limit,
            cursor: None,
            buf: VecDeque::new(),
            done: false,
        }
    }

    /// Poll until the slice is `succeeded` or `failed` and return it. A failed slice is not an
    /// error: read its `error`. Runs out with [`Error::Timeout`].
    pub async fn wait(&self, id: &str, opts: WaitOptions) -> Result<Slice> {
        let deadline = tokio::time::Instant::now() + opts.timeout;
        loop {
            let s = self.get(id).await?;
            if matches!(s.status, SliceStatus::Succeeded | SliceStatus::Failed) {
                return Ok(s);
            }
            if tokio::time::Instant::now() + opts.interval > deadline {
                return Err(Error::Timeout(format!(
                    "slice {id} still {:?} after {:?}",
                    s.status, opts.timeout
                )));
            }
            tokio::time::sleep(opts.interval).await;
        }
    }
}

/// Auto-paginating iterator over slices, from [`Slices::list_all`].
pub struct SlicePager<'a> {
    slices: Slices<'a>,
    limit: Option<u32>,
    cursor: Option<String>,
    buf: VecDeque<Slice>,
    done: bool,
}

impl SlicePager<'_> {
    pub async fn next(&mut self) -> Result<Option<Slice>> {
        loop {
            if let Some(s) = self.buf.pop_front() {
                return Ok(Some(s));
            }
            if self.done {
                return Ok(None);
            }
            let page = self
                .slices
                .list(ListParams {
                    limit: self.limit,
                    cursor: self.cursor.take(),
                })
                .await?;
            self.buf.extend(page.data);
            match page.next_cursor {
                Some(c) => self.cursor = Some(c),
                None => self.done = true,
            }
        }
    }
}

#[derive(Clone, Copy)]
pub struct Models<'a>(&'a Client);

impl Models<'_> {
    pub async fn get(&self, id: &str) -> Result<Model> {
        self.0
            .request(Req::new(Method::GET, format!("/v1/models/{}", enc(id))))
            .await
    }

    pub async fn delete(&self, id: &str) -> Result<Model> {
        self.0
            .request(Req::new(Method::DELETE, format!("/v1/models/{}", enc(id))))
            .await
    }
}

#[derive(Clone, Copy)]
pub struct Engines<'a>(&'a Client);

impl Engines<'_> {
    pub async fn list(&self) -> Result<Vec<Engine>> {
        let r: Data<Vec<Engine>> = self.0.request(Req::new(Method::GET, "/v1/engines")).await?;
        Ok(r.data)
    }

    /// Like `list`, but also returns retired releases, for a changelog.
    pub async fn list_all(&self) -> Result<Vec<Engine>> {
        let mut req = Req::new(Method::GET, "/v1/engines");
        req.query.push(("status", "all".to_string()));
        let r: Data<Vec<Engine>> = self.0.request(req).await?;
        Ok(r.data)
    }

    pub async fn printers(&self, release: &str) -> Result<Vec<Printer>> {
        let req = Req::new(
            Method::GET,
            format!("/v1/engines/{}/printers", enc(release)),
        );
        let r: Data<Vec<Printer>> = self.0.request(req).await?;
        Ok(r.data)
    }

    pub async fn processes(&self, release: &str, printer: &str) -> Result<Vec<Process>> {
        let r: Data<Vec<Process>> = self
            .0
            .request(self.printer_req(release, "processes", printer))
            .await?;
        Ok(r.data)
    }

    pub async fn filaments(&self, release: &str, printer: &str) -> Result<Vec<Filament>> {
        let r: Data<Vec<Filament>> = self
            .0
            .request(self.printer_req(release, "filaments", printer))
            .await?;
        Ok(r.data)
    }

    pub async fn plate_types(&self, release: &str, printer: &str) -> Result<Vec<String>> {
        let r: Data<Vec<String>> = self
            .0
            .request(self.printer_req(release, "plate-types", printer))
            .await?;
        Ok(r.data)
    }

    fn printer_req(&self, release: &str, what: &str, printer: &str) -> Req {
        let mut req = Req::new(Method::GET, format!("/v1/engines/{}/{what}", enc(release)));
        req.query.push(("printer", printer.to_string()));
        req
    }
}

#[derive(Clone, Copy)]
pub struct Presets<'a>(&'a Client);

impl Presets<'_> {
    /// Upload presets exported from a desktop slicer. `slicer` is needed except for `.ini`.
    pub async fn create(&self, file: Upload, slicer: Option<Slicer>) -> Result<Vec<Preset>> {
        let (filename, data) = file.read().await?;
        let mut parts = vec![Part {
            name: "file",
            filename: Some(filename),
            data,
        }];
        if let Some(s) = slicer {
            parts.push(Part {
                name: "slicer",
                filename: None,
                data: s.as_str().into(),
            });
        }
        let mut req = Req::new(Method::POST, "/v1/presets");
        req.body = Body::Multipart(parts);
        let r: Data<Vec<Preset>> = self.0.request(req).await?;
        Ok(r.data)
    }

    pub async fn list(&self) -> Result<Vec<Preset>> {
        let r: Data<Vec<Preset>> = self.0.request(Req::new(Method::GET, "/v1/presets")).await?;
        Ok(r.data)
    }

    pub async fn get(&self, id: &str) -> Result<Preset> {
        self.0
            .request(Req::new(Method::GET, format!("/v1/presets/{}", enc(id))))
            .await
    }

    /// Rename a preset. It is checked again on every release.
    pub async fn update(&self, id: &str, name: &str) -> Result<Preset> {
        let req = Req::new(Method::PATCH, format!("/v1/presets/{}", enc(id)))
            .json(&json!({ "name": name }))?;
        self.0.request(req).await
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        self.0
            .send(Req::new(Method::DELETE, format!("/v1/presets/{}", enc(id))))
            .await?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Pricing<'a>(&'a Client);

impl Pricing<'_> {
    /// The organisation's pricing rules, or `None` when none are set.
    pub async fn get(&self) -> Result<Option<PricingRules>> {
        let r: Data<Option<PricingRules>> =
            self.0.request(Req::new(Method::GET, "/v1/pricing")).await?;
        Ok(r.data)
    }

    pub async fn set(&self, rules: &PutPricing) -> Result<PricingRules> {
        let req = Req::new(Method::PUT, "/v1/pricing").json(rules)?;
        let r: Data<Option<PricingRules>> = self.0.request(req).await?;
        r.data
            .ok_or_else(|| Error::Decode("PUT /v1/pricing returned no rules".into()))
    }

    pub async fn delete(&self) -> Result<()> {
        self.0.send(Req::new(Method::DELETE, "/v1/pricing")).await?;
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub struct Slicers<'a>(&'a Client);

impl Slicers<'_> {
    pub async fn list(&self) -> Result<Vec<SlicerConfig>> {
        let r: Data<Vec<SlicerConfig>> =
            self.0.request(Req::new(Method::GET, "/v1/slicers")).await?;
        Ok(r.data)
    }

    pub async fn update(&self, slicer: Slicer, update: &SlicerUpdate) -> Result<SlicerConfig> {
        let req =
            Req::new(Method::PUT, format!("/v1/slicers/{}", enc(slicer.as_str()))).json(update)?;
        self.0.request(req).await
    }
}
