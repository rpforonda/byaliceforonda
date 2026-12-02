//! /media-kit: a placeholder for Alice's media kit, which Ro will fill in later. Each part says
//! "coming soon" and holds no numbers; the downloads are disabled until there are files.
//! Styles: `styles/pages/creator.css`.
use crate::pages::home::{INSTAGRAM_URL, TIKTOK_URL};
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/media-kit",
        "Media Kit | Alice Foronda",
        "The media kit for Alice Foronda, artist, children's author and content creator: about Alice, the channels, content formats and how to work together.",
    )
    // TODO(copy): drop .noindex() once the media kit is filled in, so it's indexed and listed in
    // the sitemap.
    .noindex()
}

/// One part of the kit that isn't filled in yet.
fn placeholder(id: &'static str, title: &'static str, note: &'static str) -> impl IntoView {
    view! {
        <section aria-labelledby=id class="creator-card p-5 md:p-6">
            <h2 id=id class="text-xl font-black lowercase text-[#352f47]">
                {title} " " <span class="creator-soon">"coming soon"</span>
            </h2>
            <p class="creator-placeholder mt-3">{note}</p>
        </section>
    }
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="text-[#4c465f]">
            <div class="page-shell py-12 md:py-16">
                <div class="mx-auto max-w-2xl text-center">
                    <p class="creator-eyebrow">"for brands & media"</p>
                    <h1 class="fluid-text-4xl-5xl mt-3 text-4xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-5xl">
                        "media kit"
                    </h1>
                    <p class="fluid-text-base-lg mt-4 text-base leading-relaxed md:text-lg">
                        "The full media kit is on its way. Until then, send an inquiry and Alice will reply by email."
                    </p>
                    <div class="mt-6 flex flex-wrap justify-center gap-3">
                        <a href="/collaborate" class="creator-button">"work with me"</a>
                    </div>
                </div>

                <div class="mx-auto mt-12 grid max-w-4xl gap-4 md:grid-cols-2">
                    // TODO(copy): Alice's bio for brands (the about page has Alice's story).
                    <section aria-labelledby="kit-about" class="creator-card p-5 md:p-6 md:col-span-2">
                        <h2 id="kit-about" class="text-xl font-black lowercase text-[#352f47]">"about alice"</h2>
                        <p class="mt-3">
                            "Alice J. Foronda is a second-generation Korean American artist and content creator from \
                             Southern California, now living in Baden-Württemberg, Germany, and the author of the \
                             children’s picture book "
                            <a href="/book" class="font-semibold underline underline-offset-2">"Crosby’s Cosmic Adventure"</a>
                            "."
                        </p>
                        <p class="mt-3 text-sm font-bold text-[#352f47]">
                            <a href=INSTAGRAM_URL target="_blank" rel="noopener noreferrer" class="underline underline-offset-4">
                                "Instagram @byaliceforonda"
                            </a>
                            " · "
                            <a href=TIKTOK_URL target="_blank" rel="noopener noreferrer" class="underline underline-offset-4">
                                "TikTok @catchupwithalice"
                            </a>
                            " · "
                            <a href="/about" class="underline underline-offset-4">"Alice’s story"</a>
                        </p>
                    </section>
                    // TODO(copy): audience numbers and demographics per channel, with the date they were taken.
                    {placeholder("kit-audience", "audience", "Followers, reach and audience details for each channel will be listed here.")}
                    // TODO(copy): the formats Alice offers (e.g. posts, short videos, stories).
                    {placeholder("kit-formats", "content formats", "The kinds of content Alice creates for brands will be listed here.")}
                    // TODO(copy): past collaborations, only with the brands' permission.
                    {placeholder("kit-work", "past work", "Examples of past collaborations will be shown here.")}
                    <section aria-labelledby="kit-rates" class="creator-card p-5 md:p-6">
                        <h2 id="kit-rates" class="text-xl font-black lowercase text-[#352f47]">"rates"</h2>
                        <p class="mt-3">
                            "Rates are shared on request. Tell Alice about your project in an "
                            <a href="/collaborate#inquiry" class="font-semibold underline underline-offset-2">"inquiry"</a> "."
                        </p>
                    </section>
                    // TODO(copy): put the media kit PDF and press photos in public/ and turn these
                    // into real download links.
                    <section aria-labelledby="kit-downloads" class="creator-card p-5 md:p-6 md:col-span-2">
                        <h2 id="kit-downloads" class="text-xl font-black lowercase text-[#352f47]">
                            "downloads " <span class="creator-soon">"coming soon"</span>
                        </h2>
                        <div class="mt-4 flex flex-wrap gap-3">
                            <a role="link" aria-disabled="true" class="creator-button-outline">"media kit (PDF)"</a>
                            <a role="link" aria-disabled="true" class="creator-button-outline">"press photos"</a>
                        </div>
                        <p class="mt-3 text-sm">"These downloads aren’t available yet."</p>
                    </section>
                </div>
            </div>
        </section>
    }
}
