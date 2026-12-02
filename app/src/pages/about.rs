//! About Alice: her hello letter over a pinned photo. Ported from `src/routes/about/+page.svelte`;
//! its styles are in `styles/pages/about.css`. The letter's typefaces (Lora, Ms Madi) are
//! self-hosted with the rest of the site's fonts (scripts/build.sh).
use crate::components::page_backdrop::PageBackdrop;
use crate::seo::{PageMeta, SITE_URL, author, use_title};
use leptos::prelude::*;
use serde_json::json;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/about",
        "About Alice Foronda — Children's Book Author",
        "Alice J. Foronda is a Korean American children's author from Southern California, now living in Germany, and the creator of Crosby the crocodile.",
    )
    .json_ld(json!({
        "@context": "https://schema.org",
        "@type": "ProfilePage",
        "url": format!("{SITE_URL}/about"),
        "mainEntity": author(),
    }))
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    view! {
        <h1 class="sr-only">"About Alice Foronda"</h1>

        // 1086px is all there is of this photo, so it's shown at that size at most (`natural`)
        <PageBackdrop
            src="/assets/charime.jpeg"
            alt="Author Alice Foronda"
            natural=true
            width=1086
            height=724
        />

        // relative, so it paints over the pinned backdrop; over-backdrop (app.css) starts it low
        // so the photo shows first
        <section class="over-backdrop relative flex min-h-[35vh] items-center justify-center pt-4 pb-8 sm:min-h-[45vh] sm:pt-6 sm:pb-12 md:min-h-[50vh] md:pt-8 md:pb-16">
            <div class="page-shell flex justify-center">
                // Alice's hello letter, as real text so it stays sharp and is easy to edit
                <article class="letter" aria-labelledby="letter-hello">
                    <h2 id="letter-hello" class="letter-script letter-hello">
                        "Hello."
                    </h2>
                    <p>
                        "I’m Alice." <br />
                        "I’m a second-generation Korean American author who was born and raised in Southern \
                         California."
                    </p>
                    <p>
                        "I have always loved words, but never had the courage to write them down until my mother’s \
                         sudden passing. That single experience changed my world. While the journey has been heavy, \
                         it has also been incredibly inspiring. This experience has provided me with the opportunity \
                         to take a chance and to put my words and stories out there to share them with others like \
                         you."
                    </p>
                    <p>
                        "I wrote " <cite>"Crosby’s Cosmic Adventure"</cite>
                        " starting with the last page. Here, he talks \
                         about how he now sees his weaknesses, as strengths. He talks about his mindset \
                         transformation, and how that has helped him become a better version of himself. I created \
                         Crosby to connect with those who are sometimes unsure of themselves, who, at times, have a \
                         hard time believing in themselves, and for those who sometimes feel left out. I see so much \
                         of myself in Crosby, and he has brought me a comfort I wish I had as a child."
                    </p>
                    <p>
                        "I hope to write more stories with characters we can all see ourselves in, as a reminder \
                         that experiencing life and all its obstacles is a universal struggle, and that you are not \
                         alone."
                    </p>
                    <p>
                        "I currently live in Baden-Württemberg, Germany with my wonderful family. When I’m not \
                         writing stories, you can find me playing volleyball, practicing my German, or making epic \
                         breakfast sandwiches."
                    </p>
                    <p>"Thank you for being here."</p>
                    <p>
                        "Sincerely," <br />
                        <span class="letter-script letter-signature">"Alice J. Foronda"</span>
                    </p>
                </article>
            </div>
        </section>
    }
}
