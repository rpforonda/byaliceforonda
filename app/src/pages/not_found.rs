use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/404",
        "Page not found | Alice Foronda",
        "This page doesn't exist.",
    )
    .noindex()
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell flex min-h-[55vh] flex-col items-center justify-center py-16 text-center">
            <h1 class="text-4xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-5xl">"page not found"</h1>
            <p class="mt-6 text-[#5c3d33]"><a class="font-semibold underline" href="/">"Go to the home page"</a></p>
        </section>
    }
}
