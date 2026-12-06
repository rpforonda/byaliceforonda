//! Where to buy the book: Amazon (paperback). The Shopify store is closed.
//! Ported from `src/lib/BuyButtons.svelte`.

use crate::seo::AMAZON_URL;
use leptos::prelude::*;

const STAR_PATH: &str = "M11.049 2.927c.3-.921 1.603-.921 1.902 0l1.519 4.674a1 1 0 00.95.69h4.915c.969 0 1.371 1.24.588 1.81l-3.976 2.888a1 1 0 00-.363 1.118l1.518 4.674c.3.922-.755 1.688-1.538 1.118l-3.976-2.888a1 1 0 00-1.176 0l-3.976 2.888c-.783.57-1.838-.197-1.538-1.118l1.518-4.674a1 1 0 00-.363-1.118l-3.976-2.888c-.784-.57-.38-1.81.588-1.81h4.914a1 1 0 00.951-.69l1.519-4.674z";

fn star() -> impl IntoView {
    view! {
        <svg
            xmlns="http://www.w3.org/2000/svg"
            class="h-5 w-5 flex-shrink-0"
            fill="none"
            viewBox="0 0 24 24"
            stroke="currentColor"
            stroke-width="2"
            aria-hidden="true"
        >
            <path stroke-linecap="round" stroke-linejoin="round" d=STAR_PATH />
        </svg>
    }
}

#[component]
pub fn BuyButtons(
    /// Extra classes for the wrapper.
    #[prop(optional, into)]
    class: String,
) -> impl IntoView {
    view! {
        <div class=format!("flex flex-wrap items-center justify-center gap-3 {class}")>
            <a
                href=AMAZON_URL
                target="_blank"
                rel="noopener noreferrer"
                class="inline-flex items-center gap-2 rounded-full bg-[#c8260a] px-8 py-3 text-lg font-black uppercase tracking-widest text-white shadow-lg transition hover:bg-[#a51f08] active:scale-95"
            >
                {star()}
                <span class="trim-text">"buy on amazon"</span>
                {star()}
                <span class="trim-text rounded-full bg-white/20 px-2 py-0.5 text-[0.65rem] tracking-wider normal-case [--pad-y:0.125rem]">
                    "paperback"
                </span>
            </a>
        </div>
    }
    // erased, so pages that nest it deeply keep a small view type
    .into_any()
}
