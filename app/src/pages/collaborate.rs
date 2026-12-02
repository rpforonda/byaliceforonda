//! /collaborate: for companies that want to work with Alice on social media content. What a
//! collaboration can look like, how it works, and the inquiry form (`POST /api/inquiries`).
//! No payments are taken here. Styles: `styles/pages/creator.css`.
use crate::components::inquiry_form::InquiryForm;
use crate::pages::home::{INSTAGRAM_URL, TIKTOK_URL};
use crate::seo::{PageMeta, SITE_URL, author, use_title};
use leptos::prelude::*;
use serde_json::json;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/collaborate",
        "Work with Alice Foronda | Brand Collaborations & Media Inquiries",
        "Brands and media can reach Alice Foronda, artist, children's author and content creator, about social media content and collaborations. Send an inquiry or see the media kit.",
    )
    .json_ld(json!({
        "@context": "https://schema.org",
        "@type": "ContactPage",
        "url": format!("{SITE_URL}/collaborate"),
        "about": author(),
    }))
}

struct Idea {
    title: &'static str,
    text: &'static str,
}

// TODO(copy): confirm the kinds of collaboration Alice offers; these only restate what the site
// already shows (Alice's Instagram and TikTok, the book, the art).
const IDEAS: [Idea; 3] = [
    Idea {
        title: "instagram & tiktok",
        text: "Content made for Alice’s own channels, in Alice’s own voice, about your product or campaign.",
    },
    Idea {
        title: "art & storytelling",
        text: "Ideas that draw on Alice’s work as an artist and the author of a children’s picture book.",
    },
    Idea {
        title: "something else",
        text: "Have a different idea? Tell Alice about it in the form below.",
    },
];

const STEPS: [(&str, &str); 3] = [
    (
        "send an inquiry",
        "Tell Alice about your brand, the idea and your timeline with the form below.",
    ),
    (
        "hear back by email",
        "Alice replies by email to talk through the details.",
    ),
    (
        "agree on the details",
        "Content, timing and terms are agreed directly with Alice. This site takes no payments.",
    ),
];

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <section class="text-[#4c465f]">
            <div class="page-shell py-12 md:py-16">
                <div class="mx-auto max-w-2xl text-center">
                    <p class="creator-eyebrow">"brands & media"</p>
                    <h1 class="fluid-text-4xl-5xl mt-3 text-4xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-5xl">
                        "work with me"
                    </h1>
                    <p class="fluid-text-base-lg mt-4 text-base leading-relaxed md:text-lg">
                        "I’m Alice, an artist, children’s author and content creator. If your company would like to \
                         work together on social media content, send an inquiry below."
                    </p>
                    <div class="mt-6 flex flex-wrap justify-center gap-3">
                        <a href="#inquiry" class="creator-button">"send an inquiry"</a>
                        <a href="/media-kit" class="creator-button-outline">"media kit"</a>
                    </div>
                </div>

                <h2 class="fluid-text-2xl-3xl mt-14 text-center text-2xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-3xl">
                    "what we could make"
                </h2>
                <ul class="mt-6 grid gap-4 md:grid-cols-3">
                    {IDEAS
                        .iter()
                        .map(|idea| {
                            view! {
                                <li class="creator-card p-5 md:p-6">
                                    <h3 class="text-lg font-black lowercase text-[#352f47]">{idea.title}</h3>
                                    <p class="mt-2">{idea.text}</p>
                                </li>
                            }
                        })
                        .collect_view()}
                </ul>
                <p class="mt-5 text-center text-sm font-bold text-[#352f47]">
                    "See the channels: "
                    <a href=INSTAGRAM_URL target="_blank" rel="noopener noreferrer" class="underline underline-offset-4">
                        "Instagram @byaliceforonda"
                    </a>
                    " · "
                    <a href=TIKTOK_URL target="_blank" rel="noopener noreferrer" class="underline underline-offset-4">
                        "TikTok @catchupwithalice"
                    </a>
                </p>

                <h2 class="fluid-text-2xl-3xl mt-14 text-center text-2xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-3xl">
                    "how it works"
                </h2>
                <ol class="mx-auto mt-6 grid max-w-4xl gap-4 md:grid-cols-3">
                    {STEPS
                        .iter()
                        .enumerate()
                        .map(|(i, (title, text))| {
                            view! {
                                <li class="creator-card p-5">
                                    <span
                                        class="inline-flex h-9 w-9 items-center justify-center rounded-full bg-[#352f47] font-black text-white"
                                        aria-hidden="true"
                                    >
                                        {i + 1}
                                    </span>
                                    <h3 class="mt-3 text-lg font-black lowercase text-[#352f47]">{*title}</h3>
                                    <p class="mt-1">{*text}</p>
                                </li>
                            }
                        })
                        .collect_view()}
                </ol>
            </div>
        </section>

        <section id="inquiry" aria-labelledby="inquiry-heading" class="scroll-mt-6 text-[#4c465f] md:scroll-mt-[156px]">
            <div class="page-shell pt-8 pb-16 md:pb-20">
                <h2
                    id="inquiry-heading"
                    class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-3xl"
                >
                    "media & collaboration inquiry"
                </h2>
                <p class="mx-auto mt-4 max-w-xl text-center">
                    "For companies and media. Looking for custom art or a 3D print instead? Order from "
                    <a href="/hoksi-haus" class="font-semibold underline underline-offset-2">"Hoksi Haus"</a> "."
                </p>
                <div class="mx-auto mt-6 max-w-2xl">
                    <InquiryForm />
                </div>
            </div>
        </section>
    }
}
