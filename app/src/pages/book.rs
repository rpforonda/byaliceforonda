//! The book page: Crosby's Cosmic Adventure as a product (sold on Amazon; this site takes no
//! payments), the characters, the freebies and the Crosby's Crew newsletter popup (the last two
//! moved here from the home page). Ported from `src/routes/book/+page.svelte`.
use crate::components::buy_buttons::BuyButtons;
use crate::components::characters::Characters;
use crate::components::newsletter_popup::NewsletterPopup;
use crate::components::page_backdrop::PageBackdrop;
use crate::seo::{AMAZON_URL, PageMeta, author, book, use_title};
use leptos::prelude::*;
use serde_json::json;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/book",
        "Crosby's Cosmic Adventure | Picture Book by Alice Foronda",
        "Crosby the crocodile is nervous about trying something new. With help from Carla and Tank, he discovers how brightly he can shine. A starry picture book for ages 4–8, in paperback on Amazon.",
    )
    .json_ld(json!({ "@context": "https://schema.org", "@graph": [book(), author()] }))
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <h1 class="sr-only">"Crosby's Cosmic Adventure by Alice Foronda"</h1>

        <PageBackdrop
            src="/assets/lionking.webp"
            alt="Crosby, Carla and Tank gazing up at a starry night sky, an illustration from Crosby's Cosmic Adventure"
            width=1920
            height=903
        />

        // relative, so it paints over the pinned backdrop; it starts at the top and fades in
        // (fade-in-late, app.css), so the photo shows for a moment first
        <section class="fade-in-late relative w-full min-h-screen">
            <div class="page-shell pt-14 pb-10 md:pt-20 md:pb-14">
                <div class="flex w-full flex-col items-center gap-8 lg:flex-row lg:items-center lg:justify-center lg:gap-8">
                    <div class="relative w-full max-w-md">
                        <img
                            src="/assets/darkblob.png"
                            width="472"
                            height="367"
                            alt=""
                            aria-hidden="true"
                            class="w-full h-auto object-contain"
                            decoding="async"
                            loading="lazy"
                        />
                        <img
                            src="/assets/crosby-cover.webp"
                            alt="Crosby's Cosmic Adventure cover"
                            width="660"
                            height="825"
                            class="absolute left-1/2 top-1/2 z-10 w-[74%] h-auto -translate-x-1/2 -translate-y-1/2 -rotate-6 object-contain drop-shadow-[0_14px_24px_rgba(0,0,0,0.35)]"
                            decoding="async"
                            loading="lazy"
                        />
                    </div>
                    <div class="w-full max-w-lg">
                        <a
                            href=AMAZON_URL
                            target="_blank"
                            rel="noopener noreferrer"
                            style="width: 100%; display: block;"
                        >
                            <img
                                src="/assets/nowavailable.webp"
                                width="496"
                                height="454"
                                alt="Now available: buy Crosby's Cosmic Adventure"
                                class="w-full h-auto cursor-pointer object-contain"
                                decoding="async"
                                loading="lazy"
                            />
                        </a>
                    </div>
                </div>
                <BuyButtons class="mt-6" />
                <div class="mt-8 flex w-full justify-center md:mt-10">
                    <img
                        src="/assets/description.webp"
                        width="1054"
                        height="558"
                        alt="About the book"
                        aria-describedby="book-description"
                        class="w-full max-w-5xl h-auto object-contain"
                        decoding="async"
                        loading="lazy"
                    />
                    // The description is artwork; this is its text for screen readers and search engines.
                    <div id="book-description" class="sr-only">
                        <h2>"About the book"</h2>
                        <p>
                            "\"My tail's too thick. And my claws too long. Don't you think I'll do this all wrong?\""
                        </p>
                        <p>
                            "Have you ever felt a little nervous about trying something new? Or had a misunderstanding \
                             with friends? You're not alone."
                        </p>
                        <p>
                            "Crosby the crocodile faces these challenges too. But with a little courage and some help \
                             from his friends Carla the capybara and Tank the turtle, Crosby discovers just how \
                             brightly he can shine."
                        </p>
                        <p>
                            "Perfect for ages 4–8. Join Crosby and his crew on a starry adventure where they discover \
                             an obstacle course in space and learn what it means to be a true friend."
                        </p>
                        <p>"A heartwarming story about bravery, belonging, and believing in yourself."</p>
                    </div>
                </div>
            </div>
            // full width, so it paints over the pinned photo as it scrolls up
            <Characters />
            {freebies_block()}
        </section>
        <NewsletterPopup />
    }
}

/// The free coloring pages and Crosby's Cosmic Dash, linked from here rather than the main nav.
fn freebies_block() -> AnyView {
    view! {
        <div class="relative w-full bg-[#fbf7f2]">
            <div class="page-shell flex flex-col items-center gap-4 py-12 text-center md:py-16">
                <h2 class="fluid-text-2xl-3xl text-2xl font-black lowercase tracking-[0.04em] text-[#3a1a14] md:text-3xl">
                    "freebies for young readers"
                </h2>
                <p class="max-w-xl text-[#5c3d33]">
                    "Printable Crosby, Carla and Tank coloring pages, and Crosby’s Cosmic Dash, a free browser \
                     game starring all three friends."
                </p>
                <div class="mt-2 flex flex-wrap justify-center gap-3">
                    <a href="/freebies" class="creator-button">"coloring pages"</a>
                    <a href="/freebies/cosmic-dash" class="creator-button-outline">"play cosmic dash"</a>
                </div>
            </div>
        </div>
    }
    .into_any()
}
