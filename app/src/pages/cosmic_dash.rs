//! /freebies/cosmic-dash: Crosby's Cosmic Dash, the canvas game, on its own page.
//! Port of `src/routes/freebies/cosmic-dash/+page.svelte`; the page's `.game-width` rule is in
//! `styles/pages/cosmic-dash.css`.
use crate::components::cosmic_dash_game::CosmicDashGame;
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/freebies/cosmic-dash",
        "Crosby's Cosmic Dash — a Free Game | Crosby's Cosmic Adventure",
        "Play Crosby's Cosmic Dash, a free browser game: run with Crosby, Carla or Tank, hop over moon rocks, dodge comets and collect stars to power up special moves.",
    )
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell flex flex-col items-center py-12 text-center md:py-16">
            <a href="/freebies" class="self-start text-sm font-bold lowercase text-[#4c465f] hover:text-[#d2234c]">
                "← all freebies"
            </a>
            <h1 class="fluid-text-4xl-5xl mt-4 text-4xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-5xl">
                "crosby's cosmic dash"
            </h1>
            <p class="mx-auto mt-2 mb-6 max-w-xl text-base text-[#4c465f]">
                "Blast off with Crosby and friends! Pick your friend, then hop over moon rocks and space crystals, dodge shooting comets, and collect stars to power up a special move."
            </p>
            <div class="game-width">
                <CosmicDashGame />
            </div>
        </section>
    }
}
