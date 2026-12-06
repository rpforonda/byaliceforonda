//! A photo pinned behind the page: it fills the screen below the header and stays put while the
//! page's content scrolls over it. The content that goes over it must be positioned (e.g.
//! `relative`) and come after it, or the photo paints on top of it.
//! Ported from `src/lib/PageBackdrop.svelte`; its styles are in `styles/pages/page-backdrop.css`.

use leptos::prelude::*;

#[component]
pub fn PageBackdrop(
    /// Image URL, e.g. "/assets/lionking.webp".
    src: &'static str,
    alt: &'static str,
    /// The image's own size, so the browser can reserve its space before it loads.
    #[prop(optional)]
    width: Option<u32>,
    #[prop(optional)] height: Option<u32>,
) -> impl IntoView {
    view! {
        <div class="page-backdrop">
            <img
                src=src
                alt=alt
                width=width
                height=height
                class="page-backdrop-image"
                fetchpriority="high"
            />
        </div>
    }
}
