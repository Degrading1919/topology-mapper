//! # tm-model — the shared network data model and backend contract
//!
//! This crate is the **only** thing the frontend (`tm-app`) and the
//! reconstruction/analysis backend share. It holds:
//!
//! * [`net`] — the vendor-neutral network model (devices, interfaces, links,
//!   subnets, VRFs, routing sessions, tunnels, findings, evidence).
//! * [`api`] — the [`api::Backend`] trait plus every request/response type the
//!   frontend sends to or expects from the backend.
//! * [`wire`] — the JSON envelope used when the backend runs as a separate
//!   executable (stdin/stdout), so the backend can be developed and tested
//!   without linking the frontend.
//!
//! Everything is plain data with `serde` derives. JSON is the canonical
//! serialisation; field names are `snake_case`, enums are tagged with
//! `snake_case` strings. See `contract/` at the repository root for example
//! payloads that are validated by this crate's tests.

pub mod api;
pub mod net;
pub mod wire;

pub use net::*;

/// Version of the network model schema. Bump the major part on breaking
/// changes. Frontend refuses models whose major version differs.
pub const SCHEMA_VERSION: &str = "1.0";
