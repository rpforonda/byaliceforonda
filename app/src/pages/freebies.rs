//! Freebies: the Cosmic Dash game promo and the coloring pages. Ported from
//! `src/routes/freebies/+page.svelte`; its styles are in `styles/pages/freebies.css`.
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/freebies",
        "Free Coloring Pages & Game | Crosby's Cosmic Adventure",
        "Free printable Crosby, Carla and Tank coloring pages, plus Crosby's Cosmic Dash, a free browser game starring all three friends.",
    )
}

// the game's own sprites, so they're already cached when someone clicks through to play
const CROSBY_SPRITE: &str = "/assets/game/crosby.webp";
const CARLA_SPRITE: &str = "/assets/game/carla.webp";
const TANK_SPRITE: &str = "/assets/game/tank.webp";

const CROSBY_COLORING_PAGE_PDF: &str = "/Crosby Coloring Page.pdf";
const TANK_COLORING_PAGE_PDF: &str = "/Tank Coloring Page.pdf";
const CARLA_COLORING_PAGE_PDF: &str = "/Carla Coloring Page.pdf";

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="page-shell flex min-h-[55vh] flex-col items-center justify-center py-16 text-center">
            <h1 class="fluid-text-4xl-5xl text-4xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-5xl">
                "freebies"
            </h1>

            <a
                href="/freebies/cosmic-dash"
                class="game-promo relative mt-8 block w-full max-w-xl overflow-hidden rounded-[1.25rem] border-4 border-white bg-gradient-to-b from-[#120f33] via-[#2b2466] to-[#4f3a8c] px-6 pt-6 text-center shadow-[0_10px_24px_rgba(58, 26, 20,0.22)]"
            >
                <span aria-hidden="true" class="pointer-events-none absolute inset-0">
                    <span class="absolute left-[8%] top-[18%] text-[#f3d36f]">"★"</span>
                    <span class="absolute left-[22%] top-[8%] text-xs text-white/70">"✦"</span>
                    <span class="absolute right-[10%] top-[14%] text-sm text-[#f3d36f]">"★"</span>
                    <span class="absolute right-[7%] top-[58%] text-xs text-white/60">"✦"</span>
                    <span class="absolute left-[14%] top-[48%] text-xs text-white/50">"✦"</span>
                </span>
                <span class="relative block text-xs font-bold uppercase tracking-[0.2em] text-[#ffd28d]">
                    "free game"
                </span>
                <span class="fluid-text-3xl-4xl game-promo-title relative mt-1 block text-3xl font-black uppercase text-[#f3d36f] md:text-4xl">
                    "crosby's cosmic dash"
                </span>
                <span class="fluid-text-sm-base relative mx-auto mt-2 block max-w-sm text-sm text-[#fff6e3]/90 md:text-base">
                    "Run, jump and collect stars with Crosby, Carla and Tank, each with their own special move."
                </span>
                <span class="play-btn trim-text relative mt-4 inline-block rounded-full bg-[#c8260a] px-6 py-2 [--pad-y:0.5rem] text-sm font-bold lowercase text-white shadow-[0_6px_14px_rgba(210,35,76,0.4)]">
                    "play now ▶"
                </span>
                <span aria-hidden="true" class="relative -mx-6 mt-5 flex items-end justify-center gap-5">
                    <img src=CARLA_SPRITE alt="" width="172" height="240" class="h-16 w-auto -scale-x-100" loading="lazy" />
                    <img src=CROSBY_SPRITE alt="" width="288" height="240" class="h-20 w-auto" loading="lazy" />
                    <img src=TANK_SPRITE alt="" width="211" height="240" class="h-[4.5rem] w-auto" loading="lazy" />
                </span>
                <span
                    aria-hidden="true"
                    class="relative -mx-6 block h-4 border-t-2 border-[#e9e1ff] bg-gradient-to-b from-[#a99ad8] to-[#7d6cb8]"
                ></span>
            </a>

            <h2 class="fluid-text-2xl-3xl mt-12 text-2xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-3xl">
                "coloring pages"
            </h2>
            <div class="mt-6 grid grid-cols-3 place-items-center coloring-grid">
                <a
                    href=CROSBY_COLORING_PAGE_PDF
                    target="_blank"
                    rel="noopener noreferrer"
                    aria-label="Open Crosby Coloring Page PDF"
                    class="inline-block w-[min(22vw,4.75rem)] rounded-[0.85rem] border border-white/90 bg-white p-1 shadow-[0_10px_20px_rgba(58, 26, 20,0.22)]"
                >
                    <img
                        src="/assets/crosby-coloring-thumb.webp"
                        width="152"
                        height="203"
                        alt="Crosby the crocodile coloring page"
                        class="aspect-[1430/1912] w-full h-auto rounded-[0.6rem] object-cover"
                        loading="lazy"
                        decoding="async"
                    />
                </a>
                <a
                    href=TANK_COLORING_PAGE_PDF
                    target="_blank"
                    rel="noopener noreferrer"
                    aria-label="Open Tank Coloring Page PDF"
                    class="inline-block w-[min(22vw,4.75rem)] rounded-[0.85rem] border border-white/90 bg-white p-1 shadow-[0_10px_20px_rgba(58, 26, 20,0.22)]"
                >
                    <img
                        src="/assets/tank-coloring-thumb.webp"
                        width="152"
                        height="203"
                        alt="Tank the turtle coloring page"
                        class="aspect-[1430/1912] w-full h-auto rounded-[0.6rem] object-cover"
                        loading="lazy"
                        decoding="async"
                    />
                </a>
                <a
                    href=CARLA_COLORING_PAGE_PDF
                    target="_blank"
                    rel="noopener noreferrer"
                    aria-label="Open Carla Coloring Page PDF"
                    class="inline-block w-[min(22vw,4.75rem)] rounded-[0.85rem] border border-white/90 bg-white p-1 shadow-[0_10px_20px_rgba(58, 26, 20,0.22)]"
                >
                    <img
                        src="/assets/carla-coloring-thumb.webp"
                        width="152"
                        height="203"
                        alt="Carla the capybara coloring page"
                        class="aspect-[1430/1912] w-full h-auto rounded-[0.6rem] object-cover"
                        loading="lazy"
                        decoding="async"
                    />
                </a>
            </div>
            <p class="fluid-text-base-lg mt-4 max-w-2xl text-base text-[#5c3d33] md:text-lg">
                "Free printable activities and bonus goodies are coming soon."
            </p>
        </section>
    }
}
