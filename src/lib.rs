//! The official Rust library for the Superslice API.
//!
//! ```no_run
//! use superslice::{Client, CreateSlice, Slicer, Upload, WaitOptions};
//!
//! # async fn run() -> superslice::Result<()> {
//! let client = Client::new("sk_...")?;
//! let params = CreateSlice::new(
//!     Slicer::BambuStudio,
//!     "Bambu Lab A1 0.4 nozzle",
//!     "0.20mm Standard @BBL A1",
//!     "Bambu PLA Basic @BBL A1",
//! )
//! .file(Upload::path("bracket.stl"));
//! let slice = client.slices().create(params).await?;
//! let done = client.slices().wait(&slice.id, WaitOptions::default()).await?;
//! if let Some(r) = done.result {
//!     println!("{} s, {} g", r.print_time_s, r.filament_g);
//! }
//! # Ok(()) }
//! ```

mod client;
mod error;
mod resources;
pub mod types;
pub mod webhooks;

pub use client::{Client, ClientBuilder};
pub use error::{ApiError, Error, FieldError, Result};
pub use resources::{Engines, Models, Presets, Pricing, SlicePager, Slicers, Slices, WaitOptions};
pub use types::*;
