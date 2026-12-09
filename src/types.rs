//! Request and response types. Response structs ignore unknown fields and default missing ones,
//! and response enums have an `Unknown` variant, so new API fields and values do not break parsing.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::PathBuf;

macro_rules! api_enum {
    ($(#[$m:meta])* $name:ident, $case:literal, { $($(#[$vm:meta])* $v:ident),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
        #[serde(rename_all = $case)]
        #[non_exhaustive]
        pub enum $name {
            $($(#[$vm])* $v,)+
            /// A value this library version does not know.
            #[default]
            #[serde(other)]
            Unknown,
        }
    };
}

api_enum!(Slicer, "kebab-case", { BambuStudio, CrealityPrint, ElegooSlicer, OrcaSlicer, PrusaSlicer });
api_enum!(SliceStatus, "snake_case", { AwaitingModel, Queued, Processing, Succeeded, Failed });
api_enum!(ModelStatus, "snake_case", { Fetching, Uploaded, Failed, Deleted });
api_enum!(ModelFormat, "snake_case", { Stl, #[serde(rename = "3mf")] ThreeMf });
api_enum!(PresetStatus, "snake_case", { Validating, Ready, Failed });
api_enum!(PresetKind, "snake_case", { Machine, Process, Filament });
api_enum!(
    /// How a pricing line is charged.
    Basis, "snake_case", { Gram, Hour, Order, Percent }
);
api_enum!(
    /// What a pricing variation matches: a preset, supports, a setting the slice changed or its metadata.
    VariationKind, "snake_case", { Filament, Machine, Process, Supports, Setting, Metadata }
);
api_enum!(
    /// For a 3MF: which process settings count.
    ModelSettings, "snake_case", { Preset, Model, Both }
);
api_enum!(SettingsSource, "snake_case", { Preset, Model });
api_enum!(EngineStatus, "snake_case", { Active, Deprecated, Retired });
api_enum!(SlicerMode, "snake_case", { Off, Latest, Pick });

impl Slicer {
    pub fn as_str(&self) -> &'static str {
        match self {
            Slicer::BambuStudio => "bambu-studio",
            Slicer::CrealityPrint => "creality-print",
            Slicer::ElegooSlicer => "elegoo-slicer",
            Slicer::OrcaSlicer => "orca-slicer",
            Slicer::PrusaSlicer => "prusa-slicer",
            Slicer::Unknown => "unknown",
        }
    }
}

// ---------------------------------------------------------------- requests

/// A printer, process or filament: a system preset name, or one of your own presets by id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PresetRef {
    Name(String),
    Id { preset_id: String },
}

impl PresetRef {
    /// One of your own presets, `pst_...`.
    pub fn id(preset_id: impl Into<String>) -> Self {
        PresetRef::Id {
            preset_id: preset_id.into(),
        }
    }
}

impl From<&str> for PresetRef {
    fn from(s: &str) -> Self {
        PresetRef::Name(s.into())
    }
}

impl From<String> for PresetRef {
    fn from(s: String) -> Self {
        PresetRef::Name(s)
    }
}

/// A model the API already has or can download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ModelRef {
    Id {
        id: String,
    },
    Url {
        source_url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
    },
}

/// A model file to upload: read from a path, or given as bytes.
#[derive(Debug, Clone)]
pub enum Upload {
    Path(PathBuf),
    Bytes { filename: String, data: Vec<u8> },
}

impl Upload {
    pub fn path(path: impl Into<PathBuf>) -> Self {
        Upload::Path(path.into())
    }

    pub fn bytes(filename: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Upload::Bytes {
            filename: filename.into(),
            data: data.into(),
        }
    }

    pub(crate) async fn read(self) -> crate::Result<(String, Vec<u8>)> {
        match self {
            Upload::Bytes { filename, data } => Ok((filename, data)),
            Upload::Path(p) => {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "model".into());
                Ok((name, tokio::fs::read(&p).await?))
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Supports {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build_plate_only: Option<bool>,
}

/// Parameters for `slices().create`. Give the model with `file`, `model_id` or `source_url`.
#[derive(Debug, Clone, Serialize)]
pub struct CreateSlice {
    pub slicer: Slicer,
    pub printer: PresetRef,
    pub process: PresetRef,
    pub filament: PresetRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_release: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plate_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_settings: Option<ModelSettings>,
    /// The model's size in percent, 10 to 1000; 100 is as uploaded. Not on creality-print.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// Let the slicer turn the model to print best. bambu-studio, elegoo-slicer and orca-slicer only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orient: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supports: Option<Supports>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overrides: Option<HashMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callback_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelRef>,
    #[serde(skip)]
    pub file: Option<Upload>,
    /// Sent as `Idempotency-Key`. Retries of the request are only safe with one.
    #[serde(skip)]
    pub idempotency_key: Option<String>,
}

impl CreateSlice {
    pub fn new(
        slicer: Slicer,
        printer: impl Into<PresetRef>,
        process: impl Into<PresetRef>,
        filament: impl Into<PresetRef>,
    ) -> Self {
        CreateSlice {
            slicer,
            printer: printer.into(),
            process: process.into(),
            filament: filament.into(),
            engine_release: None,
            plate_type: None,
            model_settings: None,
            scale: None,
            orient: None,
            supports: None,
            overrides: None,
            callback_url: None,
            metadata: None,
            model: None,
            file: None,
            idempotency_key: None,
        }
    }

    /// Upload a model file (multipart).
    pub fn file(mut self, file: Upload) -> Self {
        self.file = Some(file);
        self
    }

    /// Slice a model already uploaded, by id.
    pub fn model_id(mut self, id: impl Into<String>) -> Self {
        self.model = Some(ModelRef::Id { id: id.into() });
        self
    }

    /// Have the API download the model from an HTTPS URL.
    pub fn source_url(mut self, url: impl Into<String>, filename: Option<String>) -> Self {
        self.model = Some(ModelRef::Url {
            source_url: url.into(),
            filename,
        });
        self
    }

    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    pub fn engine_release(mut self, release: impl Into<String>) -> Self {
        self.engine_release = Some(release.into());
        self
    }

    pub fn plate_type(mut self, plate_type: impl Into<String>) -> Self {
        self.plate_type = Some(plate_type.into());
        self
    }

    pub fn scale(mut self, percent: f64) -> Self {
        self.scale = Some(percent);
        self
    }

    pub fn orient(mut self, orient: bool) -> Self {
        self.orient = Some(orient);
        self
    }

    pub fn callback_url(mut self, url: impl Into<String>) -> Self {
        self.callback_url = Some(url.into());
        self
    }

    pub fn metadata(mut self, metadata: Map<String, Value>) -> Self {
        self.metadata = Some(metadata);
        self
    }
}

#[derive(Debug, Clone, Default)]
pub struct ListParams {
    pub limit: Option<u32>,
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PricingLineInput {
    pub name: String,
    pub basis: Basis,
    /// Major units per gram, hour or order; a percentage for `Basis::Percent`. A decimal string.
    pub amount: String,
    pub variations: Vec<VariationInput>,
}

/// A different amount when a slice matches; the first match wins. Preset kinds use `slicer` and `preset` or `preset_id`,
/// `Supports` uses `value` "on" or "off", `Setting` uses `slicer`, `key` and `value`, `Metadata` uses `key` and `value`.
/// Fill what the kind uses and end with `..Default::default()`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct VariationInput {
    pub kind: VariationKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slicer: Option<Slicer>,
    pub amount: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// Body of `pricing().set`. Amounts are decimal strings, never floats.
#[derive(Debug, Clone, Serialize)]
pub struct PutPricing {
    pub enabled: bool,
    /// ISO 4217
    pub currency: String,
    pub minimum: String,
    pub lines: Vec<PricingLineInput>,
}

/// Body of `slicers().update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SlicerUpdate {
    Off,
    Latest,
    /// Allow these app versions, each following "latest" presets or staying on one preset version.
    Pick {
        versions: Vec<SlicerVersionChoice>,
    },
}

/// One app version in `SlicerUpdate::Pick`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SlicerVersionChoice {
    pub app_version: String,
    /// "latest" (the default when `None`), or a preset version to stay on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presets: Option<String>,
}

// --------------------------------------------------------------- responses

macro_rules! resp {
    ($(#[$m:meta])* pub struct $name:ident { $($(#[$fm:meta])* pub $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, Serialize, Deserialize)]
        #[serde(default)]
        #[non_exhaustive]
        pub struct $name { $($(#[$fm])* pub $f: $t),* }
    };
}

resp!(
    pub struct ApiProblem {
        pub code: String,
        pub message: Option<String>,
    }
);
resp!(
    pub struct SliceModel {
        pub id: String,
        pub filename: String,
        pub bytes: Option<i64>,
    }
);
resp!(
    pub struct SliceEngine {
        pub release: String,
        pub slicer: Slicer,
        pub version: String,
        pub profiles: String,
    }
);
resp!(
    pub struct SlicePreset {
        pub printer: String,
        pub process: String,
        pub filament: String,
        pub plate: Option<String>,
    }
);
resp!(
    pub struct SupportResult {
        pub enabled: bool,
        #[serde(rename = "type")]
        pub kind: Option<String>,
        pub build_plate_only: Option<bool>,
        pub filament_g: Option<f64>,
        pub print_time_s: Option<f64>,
    }
);
resp!(
    pub struct Plate {
        pub index: i64,
        pub print_time_s: f64,
        pub model_time_s: Option<f64>,
        pub silent_time_s: Option<f64>,
        pub filament_g: f64,
        pub filament_mm: f64,
        pub support_filament_g: Option<f64>,
    }
);
resp!(
    pub struct SliceResult {
        /// Total time in seconds, heating included. Quote from this.
        pub print_time_s: i64,
        pub model_time_s: Option<i64>,
        pub silent_time_s: Option<i64>,
        pub filament_g: f64,
        pub filament_mm: f64,
        pub support: SupportResult,
        pub plates: Vec<Plate>,
        pub applied: HashMap<String, String>,
    }
);
resp!(
    pub struct PriceLine {
        pub name: String,
        pub basis: Basis,
        pub amount: String,
        pub amount_minor: i64,
    }
);
resp!(
    pub struct Price {
        pub currency: String,
        /// In the currency's minor unit.
        pub total_minor: i64,
        pub lines: Vec<PriceLine>,
        pub minimum_adjustment_minor: i64,
    }
);
resp!(
    pub struct PairedSlice {
        pub id: String,
    }
);
resp!(
    pub struct Slice {
        pub id: String,
        pub status: SliceStatus,
        pub model: SliceModel,
        pub engine: SliceEngine,
        pub preset: SlicePreset,
        pub overrides: HashMap<String, String>,
        /// None when sliced as uploaded.
        pub scale: Option<f64>,
        pub orient: bool,
        pub result: Option<SliceResult>,
        pub error: Option<ApiProblem>,
        pub price: Option<Price>,
        pub settings_source: Option<SettingsSource>,
        pub paired_slice: Option<PairedSlice>,
        pub metadata: Option<Map<String, Value>>,
        pub created_at: String,
        pub finished_at: Option<String>,
    }
);
resp!(
    pub struct Model {
        pub id: String,
        pub status: ModelStatus,
        pub filename: String,
        pub format: ModelFormat,
        pub bytes: Option<i64>,
        pub sha256: Option<String>,
        pub source_url: Option<String>,
        pub error: Option<ApiProblem>,
        pub created_at: String,
        pub expires_at: Option<String>,
    }
);
resp!(
    pub struct PresetRelease {
        pub engine_release: String,
        pub status: PresetStatus,
        pub error: Option<ApiProblem>,
        pub validated_at: Option<String>,
    }
);
resp!(
    pub struct Preset {
        pub id: String,
        pub slicer: Slicer,
        pub kind: PresetKind,
        pub name: String,
        pub base: String,
        /// Values are a string or an array of strings.
        pub settings: HashMap<String, Value>,
        pub status: PresetStatus,
        pub releases: Vec<PresetRelease>,
        pub used_in_pricing: Vec<String>,
        pub created_at: String,
    }
);
resp!(
    pub struct PricingVariation {
        pub kind: VariationKind,
        pub slicer: Slicer,
        pub amount: String,
        pub preset: String,
        pub preset_id: Option<String>,
        pub preset_status: Option<PresetStatus>,
        /// Setting variations: the setting. Metadata variations: the metadata key.
        pub key: Option<String>,
        /// Supports variations: "on" or "off". Setting and metadata variations: the value that matches.
        pub value: Option<String>,
    }
);
resp!(
    pub struct PricingLine {
        pub name: String,
        pub basis: Basis,
        pub amount: String,
        pub variations: Vec<PricingVariation>,
    }
);
resp!(
    pub struct PricingRules {
        pub enabled: bool,
        pub currency: String,
        pub minimum: String,
        pub lines: Vec<PricingLine>,
        pub updated_at: String,
    }
);
resp!(
    pub struct SlicerConfig {
        pub slicer: Slicer,
        pub mode: SlicerMode,
        pub engine_releases: Vec<String>,
        pub default_engine_release: Option<String>,
        pub versions: Vec<SlicerVersion>,
    }
);
resp!(
    pub struct SlicerVersion {
        pub app_version: String,
        /// "latest", or the preset version this app version stays on.
        pub presets: String,
        /// The release it resolves to now, `None` if none is available.
        pub engine_release: Option<String>,
    }
);
resp!(
    pub struct EngineSupports {
        pub types: Vec<String>,
    }
);
resp!(
    pub struct Engine {
        pub id: String,
        pub slicer: Slicer,
        pub version: String,
        pub profiles: String,
        pub status: EngineStatus,
        pub supports: EngineSupports,
        pub released_at: Option<String>,
        /// When this app version came out. Releases sort by it, newest first.
        pub app_released_at: Option<String>,
        pub retires_at: Option<String>,
        /// The vendor's change notes for this release.
        pub notes: Option<String>,
    }
);
resp!(
    pub struct Printer {
        pub name: String,
        pub vendor: String,
        pub printer_model: Option<String>,
        pub plate_types: Option<Vec<String>>,
        pub default_process: Option<String>,
        pub default_filament: Option<String>,
        pub unsupported: Option<String>,
    }
);
resp!(
    pub struct Process {
        pub name: String,
        pub vendor: String,
    }
);
resp!(
    pub struct Filament {
        pub name: String,
        pub vendor: String,
        pub plate_types: Option<Vec<String>>,
        pub density: Option<f64>,
    }
);

/// A page of results. `next_cursor` is `None` on the last page.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Page<T> {
    pub data: Vec<T>,
    pub next_cursor: Option<String>,
}

impl<T> Default for Page<T> {
    fn default() -> Self {
        Page {
            data: Vec::new(),
            next_cursor: None,
        }
    }
}
