use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/shop",
        "Shop — Coming Soon | Alice Foronda",
        "Merchandise, signed copies of Crosby's Cosmic Adventure and more are coming soon.",
    )
    .noindex()
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell flex min-h-[55vh] flex-col items-center justify-center py-16 text-center">
            <h1 class="fluid-text-4xl-5xl text-4xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-5xl">
                "shop now"
            </h1>
            <p class="fluid-text-base-lg mt-6 max-w-2xl text-base text-[#5c3d33] md:text-lg">
                "Shop coming soon! Check back for merchandise, signed copies, and more."
            </p>
        </section>
    }
}
