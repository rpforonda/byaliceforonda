//! Hoksi Haus guest orders, shared by the site (form, status page, admin page) and the Worker.
//!
//! - [`form`]: what a customer sends, the choices it offers, and validation. Both the browser
//!   form and the Worker run the same [`form::OrderRequest::validate`], so the rules (the 3D-print
//!   colour limit included) live in one place.
//! - [`api`]: the JSON the Worker's `/api/*` endpoints take and return.
//! - [`crypto`] (feature `server`): PII encryption (AES-256-GCM), keyed hashes (HMAC-SHA256)
//!   and random tokens. Only the Worker uses it.

pub mod api;
pub mod form;
#[cfg(feature = "server")]
pub mod crypto;

/// Most colours a custom 3D print can have (the printer's hardware limit today). Raise this one
/// value when the hardware allows more; the form and the Worker both follow it.
pub const MAX_3D_PRINT_COLORS: usize = 2;

/// Largest proof image the Worker stores, in bytes. Proofs live in D1, whose largest value is
/// 2 MB; the admin page shrinks photos to fit before uploading (longest side
/// [`PROOF_MAX_DIMENSION`] px, JPEG).
pub const MAX_PROOF_BYTES: usize = 1_500_000;
pub const PROOF_MAX_DIMENSION: u32 = 2000;

/// Days the studio usually needs for an order (shown on the Hoksi Haus page).
pub const TURNAROUND_DAYS: u32 = 10;

/// Orders needed sooner than this many days are rush orders (the old Google Form: "less than
/// one week", €15 rush fee if approved).
pub const RUSH_DAYS: u32 = 7;
