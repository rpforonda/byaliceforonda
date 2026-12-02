//! TODO: port from the SvelteKit page (git show main:src/routes/...).
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new("/hoksi-haus/order-status", "admin | Alice Foronda", "")
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! { <section class="page-shell py-16"><h1>"admin"</h1></section> }
}
