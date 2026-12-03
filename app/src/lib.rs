//! catchupwithalice.com, built with Leptos.
//!
//! Every page is rendered to static HTML at build time (`src/bin/prerender.rs`, feature `ssr`)
//! so crawlers and link previews see the content, then hydrated in the browser (feature
//! `hydrate`) for the menu, the order and inquiry forms, the admin page and Crosby's Cosmic Dash. This is the same model the
//! SvelteKit site used (prerender + hydrate), and it needs no server: Cloudflare serves the
//! files, and the Worker in `worker/` only answers `/api/*`.

#![recursion_limit = "512"]

use leptos::prelude::*;
use leptos_router::{
    components::{Route, Router, Routes},
    path,
};

pub mod components;
pub mod hoksi;
pub mod layout;
pub mod pages;
pub mod prices;
pub mod seo;

use pages::*;

/// Every prerendered page: its path and its `<head>` metadata. The prerender binary writes one
/// HTML file per entry, and the sitemap lists the indexable ones.
pub fn routes() -> Vec<seo::PageMeta> {
    vec![
        home::meta(),
        about::meta(),
        collaborate::meta(),
        media_kit::meta(),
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
                    <Route path=path!("/media-kit") view=media_kit::Page />
                    <Route path=path!("/book") view=book::Page />
                    <Route path=path!("/freebies") view=freebies::Page />
                    <Route path=path!("/freebies/cosmic-dash") view=cosmic_dash::Page />
                    <Route path=path!("/hoksi-haus") view=hoksi_haus::Page />
                    <Route path=path!("/hoksi-haus/order-status") view=order_status::Page />
                    <Route path=path!("/privacy") view=privacy::Page />
                    <Route path=path!("/shop") view=shop::Page />
                    <Route path=path!("/admin") view=admin::Page />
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
