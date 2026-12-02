//! The home page: Alice as an artist and content creator who works with brands, then the book
//! and Hoksi Haus. Each section is a stacked sheet (styles/app.css); shared styles are in
//! `styles/pages/creator.css`. The book's characters and the Crosby's Crew newsletter popup that
//! used to be here are on /book now.
use crate::components::buy_buttons::BuyButtons;
use crate::hoksi::GALLERY;
use crate::seo::{PageMeta, SITE_NAME, SITE_URL, author, book, use_title};
use leptos::prelude::*;
use serde_json::json;

pub const INSTAGRAM_URL: &str = "https://instagram.com/byaliceforonda";
pub const TIKTOK_URL: &str = "https://www.tiktok.com/@catchupwithalice";

pub fn meta() -> PageMeta {
    let author = author();
    PageMeta::new(
        "/",
        "Alice Foronda — Artist, Author & Content Creator",
        "Alice Foronda is an artist, children's author and content creator. Brands can send a collaboration inquiry and find the media kit here, and the picture book Crosby's Cosmic Adventure is on Amazon.",
    )
    .json_ld(json!({
        "@context": "https://schema.org",
        "@graph": [
            {
                "@type": "WebSite",
                "@id": format!("{SITE_URL}/#website"),
                "url": format!("{SITE_URL}/"),
                "name": SITE_NAME,
                "publisher": { "@id": author["@id"].clone() },
            },
            author,
            book(),
        ],
    }))
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    // Each section is its own function, erased to AnyView, so the page's view type stays small
    // enough for the compiler.
    view! {
        {hero_section()}
        {book_section()}
        {hoksi_section()}
    }
}

/// Alice, the work, and the way in for brands.
fn hero_section() -> AnyView {
    view! {
        <section class="relative w-full bg-[#d7e6ff] text-[#4c465f]">
            <div class="page-shell grid items-center gap-8 py-10 md:py-14 lg:grid-cols-[1.1fr_1fr] lg:gap-12">
                <img
                    src="/assets/charime.jpeg"
                    width="1086"
                    height="724"
                    alt="Alice Foronda sitting on a stool in a bright studio"
                    class="w-full h-auto rounded-3xl object-cover shadow-[0_18px_40px_rgba(53,47,71,0.25)]"
                    fetchpriority="high"
                />
                <div>
                    <p class="creator-eyebrow">"artist · author · content creator"</p>
                    <h1 class="fluid-text-4xl-5xl mt-3 text-4xl font-black tracking-[0.02em] text-[#352f47] md:text-5xl">
                        "Hi, I’m Alice."
                    </h1>
                    // TODO(copy): Alice's own words about the content Alice makes and the brands
                    // Alice would like to work with (no follower counts or brand names until confirmed).
                    <p class="fluid-text-base-lg mt-4 text-base leading-relaxed md:text-lg">
                        "I’m a second-generation Korean American artist and author from Southern California, \
                         now living in Baden-Württemberg, Germany. I share my stories on Instagram and TikTok, \
                         and I work with brands on social media content."
                    </p>
                    <div class="mt-6 flex flex-wrap items-center gap-3">
                        <a href="/collaborate" class="creator-button">"work with me"</a>
                        <a href="/media-kit" class="creator-button-outline">"media kit"</a>
                    </div>
                    <p class="mt-6 flex flex-wrap items-center gap-x-5 gap-y-2 text-sm font-bold text-[#352f47]">
                        <a href=INSTAGRAM_URL target="_blank" rel="noopener noreferrer" class="underline underline-offset-4 hover:text-rose-700">
                            "Instagram @byaliceforonda"
                        </a>
                        <a href=TIKTOK_URL target="_blank" rel="noopener noreferrer" class="underline underline-offset-4 hover:text-rose-700">
                            "TikTok @catchupwithalice"
                        </a>
                        <a href="/about" class="underline underline-offset-4 hover:text-rose-700">"More about me"</a>
                    </p>
                </div>
            </div>
        </section>
    }
    .into_any()
}

/// The book as a product: cover, one line, Amazon.
fn book_section() -> AnyView {
    view! {
        <section aria-labelledby="home-book-heading" class="relative w-full bg-[#352f47] text-white">
            <div class="page-shell grid items-center gap-8 py-12 md:grid-cols-2 md:py-16">
                <a href="/book" class="mx-auto block w-full max-w-sm" aria-label="More about Crosby's Cosmic Adventure">
                    <img
                        src="/assets/crosbycoverhome.png"
                        width="464"
                        height="456"
                        alt="Crosby's Cosmic Adventure book cover"
                        class="w-full h-auto object-contain"
                        loading="lazy"
                    />
                </a>
                <div class="text-center md:text-left">
                    <p class="creator-eyebrow !text-pink-200">"the picture book"</p>
                    <h2 id="home-book-heading" class="fluid-text-3xl-4xl mt-3 text-3xl font-black md:text-4xl">
                        "Crosby’s Cosmic Adventure"
                    </h2>
                    <p class="fluid-text-base-lg mt-4 text-base leading-relaxed text-white/90 md:text-lg">
                        "A heartwarming story about friendship, bravery and believing in yourself, for ages 4–8."
                    </p>
                    <BuyButtons class="mt-6 md:justify-start" />
                    <p class="mt-5">
                        <a href="/book" class="font-bold underline underline-offset-4 hover:text-pink-200">
                            "Meet Crosby, Carla and Tank"
                        </a>
                    </p>
                </div>
            </div>
        </section>
    }
    .into_any()
}

/// Hoksi Haus: custom art and 3D prints to order.
fn hoksi_section() -> AnyView {
    view! {
        <section aria-labelledby="home-hoksi-heading" class="relative w-full bg-[#fff6e3] text-[#3c1f08]">
            <div class="page-shell py-12 text-center md:py-16">
                <h2 id="home-hoksi-heading">
                    <img
                        src="/assets/hoksi/hoksi-haus-logo.svg"
                        alt="Hoksi Haus"
                        width="268"
                        height="220"
                        class="mx-auto h-auto w-36 md:w-44"
                        loading="lazy"
                    />
                </h2>
                <p class="fluid-text-lg-xl mx-auto mt-5 max-w-xl text-lg font-semibold md:text-xl">
                    "Custom hand-painted banners, painted balls and 3D prints, made to order."
                </p>
                <ul class="mx-auto mt-8 grid max-w-4xl grid-cols-3 gap-3 md:gap-5" aria-label="Recent Hoksi Haus work">
                    {GALLERY
                        .iter()
                        .take(3)
                        .map(|photo| {
                            view! {
                                <li>
                                    <img
                                        src=photo.src()
                                        width=photo.width
                                        height=photo.height
                                        alt=photo.alt
                                        class="aspect-square w-full rounded-2xl border-2 border-[#3c1f08] object-cover"
                                        loading="lazy"
                                    />
                                </li>
                            }
                        })
                        .collect_view()}
                </ul>
                <a href="/hoksi-haus" class="hoksi-button mt-8">"order custom art"</a>
            </div>
        </section>
    }
    .into_any()
}
