//! TODO: port from the SvelteKit page (git show main:src/routes/...).
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new("/hoksi-haus", "hoksi_haus | Alice Foronda", "")
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! { <section class="page-shell py-16"><h1>"hoksi_haus"</h1></section> }
}
