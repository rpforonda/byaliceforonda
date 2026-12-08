//! The Hoksi Haus Worker: `/api/*` order and inquiry endpoints on D1, Turnstile and Cloudflare
//! Access. Everything else is served by Workers Static Assets (see wrangler.toml), after the Worker
//! sends any plain-http request to https.
//!
//! The core ([`handlers`]) is platform-independent and tested natively with [`memory`] and fakes;
//! [`d1`] and the `#[event(fetch)]` glue in [`glue`] exist only on wasm32.

pub mod access;
pub mod analytics;
pub mod confirm;
pub mod crypto;
pub mod handlers;
pub mod http;
pub mod invoice;
pub mod logo;
pub mod memory;
pub mod notify;
pub mod store;
pub mod time;
pub mod turnstile;

#[cfg(target_arch = "wasm32")]
mod d1;
#[cfg(target_arch = "wasm32")]
mod glue;
