//! Shared by the site (form, status page, admin page) and the Worker: API types, serialization
//! and validation only. Server-only code (encryption, storage, platform clients) lives in the
//! Worker, so the site never depends on backend implementation details.
//!
//! - [`form`]: what a customer sends, the choices it offers, and validation. Both the browser
//!   form and the Worker run the same [`form::OrderRequest::validate`], so the rules (the 3D-print
//!   colour limit included) live in one place.
//! - [`api`]: the JSON the Worker's `/api/*` endpoints take and return.
//! - [`filament`]: the filament types and colours in stock, which 3D print orders choose from.

pub mod agreement;
pub mod analytics;
pub mod api;
pub mod filament;
pub mod form;

/// Most colours a 3D print can have (the printer's hardware limit today). Raise this one
/// value when the hardware allows more; the form and the Worker both follow it.
pub const MAX_3D_PRINT_COLORS: usize = 2;

/// Largest proof image the Worker stores, in bytes. Proofs live in D1, whose largest value is
/// 2 MB; the admin page shrinks photos to fit before uploading (longest side
/// [`PROOF_MAX_DIMENSION`] px, JPEG).
pub const MAX_PROOF_BYTES: usize = 1_500_000;

/// Content type of a 3D proof: the admin page turns the STL into this compact mesh (see the
/// app's `mesh` module), and the order page draws it. Its data is wiped when the order closes.
pub const MODEL_PROOF_TYPE: &str = "model/x-hoksi-mesh";

/// Content type of a print proof, the final proof for a custom 3D print once its model is
/// approved: what PrusaSlicer says the print takes ([`api::PrintProof`] as JSON), read from the
/// sliced file on the admin page. The G-code itself isn't uploaded. The customer sees it with
/// the price, and approving it signs the agreement.
pub const PRINT_PROOF_TYPE: &str = "application/x-hoksi-print+json";

/// Status links stop working after this many days; customers can ask for a new one by email.
pub const TOKEN_TTL_DAYS: i64 = 90;
/// Completed or cancelled orders are deleted this many days after their last change.
pub const RETAIN_CLOSED_ORDER_DAYS: i64 = 90;
/// Any order is deleted after this many days without a change (orders nobody closed).
pub const RETAIN_ANY_ORDER_DAYS: i64 = 365;
/// Collaboration inquiries are deleted after this many days without a change.
pub const RETAIN_INQUIRY_DAYS: i64 = 180;
pub const PROOF_MAX_DIMENSION: u32 = 2000;

/// The Turnstile action each form's widget sets; the Worker accepts a token only for the form
/// it was solved in.
pub mod turnstile_action {
    /// The Hoksi Haus order form.
    pub const ORDER: &str = "order";
    /// The collaboration inquiry form.
    pub const INQUIRY: &str = "inquiry";
    /// The order-status page: the email lookup and proof feedback share its widget.
    pub const ORDER_STATUS: &str = "order-status";
}

/// Days the studio usually needs for an order (shown on the Hoksi Haus page).
pub const TURNAROUND_DAYS: u32 = 10;

/// Orders needed sooner than this many days are rush orders (the old Google Form: "less than
/// one week", €15 rush fee if approved).
pub const RUSH_DAYS: u32 = 7;
