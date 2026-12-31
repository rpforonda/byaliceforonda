//! catchupwithalice.com, built with Leptos.
//!
//! Every page is rendered to static HTML at build time (`src/bin/prerender.rs`, feature `ssr`)
//! so crawlers and link previews see the content, then hydrated in the browser (feature
//! `hydrate`) for the menu, the order and inquiry forms, the admin page and Crosby's Cosmic
//! Dash. Most pages load the smaller `hydrate` bundle; the admin page, the order status page and
//! Cosmic Dash load the `full` one (see [`FULL_BUNDLE_PATHS`] and `scripts/build.sh`). No server
//! renders pages: Workers Static Assets serves the files, and the Worker in `worker/` only
//! answers `/api/*`.

#![recursion_limit = "512"]

use leptos::prelude::*;
use leptos_router::{
    components::{Route, Router, Routes},
    path,
};

pub mod components;
pub mod filaments;
pub mod gcode;
pub mod hoksi;
pub mod layout;
pub mod mesh;
pub mod pages;
pub mod prices;
pub mod requests;
pub mod rules;
pub mod seo;

use pages::*;

/// The three routes with the most code. The `full` browser bundle and the prerender carry
/// them; the smaller bundle every other page loads swaps in [`FullLoad`], so navigating to one
/// of them loads the page, with its own bundle, from the server.
#[cfg(not(all(feature = "hydrate", not(feature = "full"))))]
mod heavy {
    pub use crate::pages::admin::Page as Admin;
    pub use crate::pages::cosmic_dash::Page as CosmicDash;
    pub use crate::pages::order_status::Page as OrderStatus;
}
#[cfg(all(feature = "hydrate", not(feature = "full")))]
mod heavy {
    pub use super::FullLoad as Admin;
    pub use super::FullLoad as CosmicDash;
    pub use super::FullLoad as OrderStatus;
}

/// Paths of the routes in [`heavy`]. Their prerendered pages load the `full` bundle.
pub const FULL_BUNDLE_PATHS: [&str; 3] = [
    "/admin",
    "/freebies/cosmic-dash",
    "/hoksi-haus/order-status",
];

/// Stands in for a route this bundle doesn't carry, for a navigation the router handled
/// anyway (links to these routes carry `rel="external"`, so the browser loads them itself).
/// The router renders this before it puts the new address in the history, so this loads the
/// address the router is moving to, once the current task ends, rather than reloading the page
/// the visitor is leaving.
#[component]
pub fn FullLoad() -> impl IntoView {
    #[cfg(feature = "hydrate")]
    {
        let location = leptos_router::hooks::use_location();
        Effect::new(move || {
            let mut target = location.pathname.get_untracked();
            let search = location.search.get_untracked();
            if !search.is_empty() {
                target.push('?');
                target.push_str(&search);
            }
            let hash = location.hash.get_untracked();
            if !hash.is_empty() && !hash.starts_with('#') {
                target.push('#');
            }
            target.push_str(&hash);
            set_timeout(
                move || {
                    let here = window().location();
                    let current = [here.pathname(), here.search(), here.hash()]
                        .into_iter()
                        .map(Result::unwrap_or_default)
                        .collect::<String>();
                    // If the router has already recorded the new address, replace that entry
                    // instead of adding a second one for the same page.
                    let _ = if current == target {
                        here.replace(&target)
                    } else {
                        here.assign(&target)
                    };
                },
                std::time::Duration::ZERO,
            );
        });
    }
}

/// Every prerendered page: its path and its `<head>` metadata. The prerender binary writes one
/// HTML file per entry, and the sitemap lists the indexable ones.
pub fn routes() -> Vec<seo::PageMeta> {
    vec![
        home::meta(),
        about::meta(),
        collaborate::meta(),
        book::meta(),
        freebies::meta(),
        cosmic_dash::meta(),
        hoksi_haus::meta(),
        order_status::meta(),
        privacy::meta(),
        shop::meta(),
        admin::meta(),
    ]
}

#[component]
pub fn App() -> impl IntoView {
    view! {
        <Router>
            <layout::Shell>
                <Routes fallback=not_found::Page>
                    <Route path=path!("/") view=home::Page />
                    <Route path=path!("/about") view=about::Page />
                    <Route path=path!("/collaborate") view=collaborate::Page />
                    <Route path=path!("/book") view=book::Page />
                    <Route path=path!("/freebies") view=freebies::Page />
                    <Route path=path!("/freebies/cosmic-dash") view=heavy::CosmicDash />
                    <Route path=path!("/hoksi-haus") view=hoksi_haus::Page />
                    <Route path=path!("/hoksi-haus/order-status") view=heavy::OrderStatus />
                    <Route path=path!("/privacy") view=privacy::Page />
                    <Route path=path!("/shop") view=shop::Page />
                    <Route path=path!("/admin") view=heavy::Admin />
                </Routes>
            </layout::Shell>
        </Router>
    }
}

/// Browser entry point: attach to the prerendered HTML instead of re-rendering it.
#[cfg(feature = "hydrate")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn hydrate() {
    console_error_panic_hook::set_once();
    leptos::mount::hydrate_body(App);
}

#[cfg(test)]
mod ui_rule_tests;
