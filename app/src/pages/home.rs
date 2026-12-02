//! The home page: hero, the green blob with the book, the newsletter popup and the characters.
//! Ported from `src/routes/+page.svelte`; its styles are in `styles/pages/home.css`.
use crate::components::buy_buttons::BuyButtons;
use crate::seo::{AMAZON_URL, PageMeta, SITE_NAME, SITE_URL, author, book, use_title};
use leptos::prelude::*;
use serde_json::json;

pub fn meta() -> PageMeta {
    let author = author();
    PageMeta::new(
        "/",
        "Alice Foronda — Author of Crosby's Cosmic Adventure",
        "Crosby's Cosmic Adventure by Alice Foronda: a picture book for ages 4–8 about friendship, bravery and believing in yourself, starring Crosby, Carla and Tank.",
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

#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
const MAILER_LITE_FORM_ID: &str = "QQryIS";

#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
fn mailer_lite_popup_url() -> String {
    format!("https://assets.mailerlite.com/jsonp/2261437/forms/{MAILER_LITE_FORM_ID}/content")
}

/// The blob drawn as a 9-slice border-image on phones and tablets (see home.css).
const GREEN_BLOB_URL: &str = "/assets/greenblob.png";

struct CharacterStar {
    left: &'static str,
    size: &'static str,
    duration: &'static str,
    delay: &'static str,
    rotate: &'static str,
}

const CHARACTER_STARS: [CharacterStar; 12] = [
    CharacterStar {
        left: "6%",
        size: "1.625rem",
        duration: "4s",
        delay: "0.3s",
        rotate: "-8deg",
    },
    CharacterStar {
        left: "14%",
        size: "2.125rem",
        duration: "4.5s",
        delay: "0.6s",
        rotate: "12deg",
    },
    CharacterStar {
        left: "22%",
        size: "1.75rem",
        duration: "3.8s",
        delay: "0.1s",
        rotate: "-6deg",
    },
    CharacterStar {
        left: "30%",
        size: "2.625rem",
        duration: "4.8s",
        delay: "0.9s",
        rotate: "10deg",
    },
    CharacterStar {
        left: "38%",
        size: "1.875rem",
        duration: "3.6s",
        delay: "0.4s",
        rotate: "-12deg",
    },
    CharacterStar {
        left: "46%",
        size: "3.125rem",
        duration: "5s",
        delay: "0.2s",
        rotate: "8deg",
    },
    CharacterStar {
        left: "54%",
        size: "2rem",
        duration: "3.9s",
        delay: "1s",
        rotate: "-10deg",
    },
    CharacterStar {
        left: "62%",
        size: "2.25rem",
        duration: "4.2s",
        delay: "0.5s",
        rotate: "6deg",
    },
    CharacterStar {
        left: "70%",
        size: "2.75rem",
        duration: "4.6s",
        delay: "0.7s",
        rotate: "-9deg",
    },
    CharacterStar {
        left: "78%",
        size: "1.75rem",
        duration: "3.5s",
        delay: "1.2s",
        rotate: "11deg",
    },
    CharacterStar {
        left: "86%",
        size: "2.375rem",
        duration: "4.3s",
        delay: "0.8s",
        rotate: "-7deg",
    },
    CharacterStar {
        left: "94%",
        size: "1.875rem",
        duration: "3.7s",
        delay: "1.4s",
        rotate: "5deg",
    },
];

struct Trait {
    label: &'static str,
    value: &'static str,
}

struct Character {
    name: &'static str,
    role: &'static str,
    summary: &'static str,
    traits: [Trait; 4],
    accent: &'static str,
    /// (src, width, height) of the character's picture
    image: (&'static str, u32, u32),
}

const CHARACTERS: [Character; 3] = [
    Character {
        name: "Crosby the Crocodile",
        role: "Gentle dreamer",
        summary: "Crosby is gentle, curious, and a little shy. With friends who cheer him on, he learns that the very traits he once hid make him a hero in the hearts of others. Courage, kindness, and a dash of starlight guide his adventures.",
        traits: [
            Trait {
                label: "Personality",
                value: "Gentle, curious, thoughtful",
            },
            Trait {
                label: "Loves",
                value: "Moonlit swims, sketching stars",
            },
            Trait {
                label: "Needs",
                value: "Encouragement and warm hugs",
            },
            Trait {
                label: "Superpower",
                value: "Soft bravery that grows",
            },
        ],
        accent: "#b8cee8",
        image: ("/assets/crosbygreen.png", 481, 519),
    },
    Character {
        name: "Carla the Capybara",
        role: "Fearless navigator",
        summary: "Carla keeps the crew together with calm confidence. She loves planning adventures, lifting spirits, and reminding everyone that bravery is something we practice together.",
        traits: [
            Trait {
                label: "Personality",
                value: "Steady, kind, collaborative",
            },
            Trait {
                label: "Loves",
                value: "Maps, music, and midnight snacks",
            },
            Trait {
                label: "Needs",
                value: "Quiet time to refuel her heart",
            },
            Trait {
                label: "Superpower",
                value: "Leading with empathy",
            },
        ],
        accent: "#ef6f3c",
        image: ("/assets/carlapink.png", 488, 512),
    },
    Character {
        name: "Tank the Turtle",
        role: "Inventor and tinkerer",
        summary: "Tank is endlessly curious and always building something new. He's the friend who experiments until the impossible suddenly works, proving that patience can be its own kind of magic.",
        traits: [
            Trait {
                label: "Personality",
                value: "Inventive, patient, playful",
            },
            Trait {
                label: "Loves",
                value: "Gadgets, puzzles, cozy corners",
            },
            Trait {
                label: "Needs",
                value: "Time to think and tinker",
            },
            Trait {
                label: "Superpower",
                value: "Turning ideas into reality",
            },
        ],
        accent: "#afab23",
        image: ("/assets/tankyellow.png", 485, 515),
    },
];

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());

    let (is_mailer_lite_open, set_mailer_lite_open) = signal(false);
    let (mailer_lite_frame_src, set_mailer_lite_frame_src) = signal(String::new());
    let backdrop_ref = NodeRef::<leptos::html::Div>::new();
    // only the browser sizes the frame (on mount and on resize)
    #[cfg(not(feature = "hydrate"))]
    let _ = set_mailer_lite_frame_src;

    let close_mailer_lite_popup = move || set_mailer_lite_open.set(false);

    let handle_mailer_lite_backdrop_click = move |event: leptos::ev::MouseEvent| {
        // only a click on the backdrop itself, not inside the dialog
        let Some(backdrop) = backdrop_ref.get_untracked() else {
            return;
        };
        let backdrop: &leptos::web_sys::EventTarget = backdrop.as_ref();
        if event.target().as_ref() == Some(backdrop) {
            close_mailer_lite_popup();
        }
    };

    // Lock the page's scroll while the popup is open.
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        let open = is_mailer_lite_open.get();
        let Some(body) = document().body() else {
            return;
        };
        let style = body.style();
        let previous_overflow = style.get_property_value("overflow").unwrap_or_default();
        let _ = style.set_property("overflow", if open { "hidden" } else { "" });
        on_cleanup(move || {
            if let Some(body) = document().body() {
                let _ = body.style().set_property("overflow", &previous_overflow);
            }
        });
    });

    // Newsletter popup: sizes its frame, and opens it after 5 s or at 75% scroll
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        use leptos::ev;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        let update_mailer_lite_frame_src = move || {
            let inner_width = window()
                .inner_width()
                .ok()
                .and_then(|w| w.as_f64())
                .unwrap_or(0.0);
            let frame_width = (inner_width - 32.0).min(765.0).max(320.0);
            set_mailer_lite_frame_src.set(format!(
                "{}?windowWidth={}",
                mailer_lite_popup_url(),
                frame_width.round() as i64
            ));
        };

        let auto_opened = Arc::new(AtomicBool::new(false));
        let maybe_auto_open_mailer_lite = move || {
            if auto_opened.load(Ordering::Relaxed) || is_mailer_lite_open.get_untracked() {
                return;
            }
            auto_opened.store(true, Ordering::Relaxed);
            set_mailer_lite_open.set(true);
        };

        update_mailer_lite_frame_src();

        let auto_popup_timeout = {
            let maybe_auto_open = maybe_auto_open_mailer_lite.clone();
            set_timeout_with_handle(move || maybe_auto_open(), Duration::from_millis(5000)).ok()
        };

        let resize = window_event_listener(ev::resize, move |_| update_mailer_lite_frame_src());

        let scroll = window_event_listener(ev::scroll, move |_| {
            let window = window();
            let scroll_height = document()
                .document_element()
                .map(|el| el.scroll_height() as f64)
                .unwrap_or(0.0);
            let inner_height = window
                .inner_height()
                .ok()
                .and_then(|h| h.as_f64())
                .unwrap_or(0.0);
            let scrollable_height = scroll_height - inner_height;
            if scrollable_height <= 0.0 {
                return;
            }
            if window.scroll_y().unwrap_or(0.0) / scrollable_height >= 0.75 {
                maybe_auto_open_mailer_lite();
            }
        });

        let keydown = window_event_listener(ev::keydown, move |event| {
            if event.key() == "Escape" && is_mailer_lite_open.get_untracked() {
                set_mailer_lite_open.set(false);
            }
        });

        on_cleanup(move || {
            if let Some(timeout) = auto_popup_timeout {
                timeout.clear();
            }
            resize.remove();
            scroll.remove();
            keydown.remove();
        });
    });

    // Each section is its own function, erased to AnyView, so the page's view type stays small
    // enough for the compiler.
    view! {
        {hero_section()}
        {green_blob_section()}
        <Show when=move || is_mailer_lite_open.get()>
            <div
                class="mailerlite-modal-backdrop"
                role="presentation"
                node_ref=backdrop_ref
                on:click=handle_mailer_lite_backdrop_click
            >
                <div
                    class="mailerlite-modal-shell"
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="mailerlite-modal-title"
                >
                    <h2 id="mailerlite-modal-title" class="sr-only">
                        "Join Crosby's Crew newsletter signup"
                    </h2>
                    <button
                        class="mailerlite-modal-close"
                        type="button"
                        aria-label="Close newsletter popup"
                        on:click=move |_| close_mailer_lite_popup()
                    >
                        <span aria-hidden="true">"×"</span>
                    </button>
                    <div class="mailerlite-modal-frame-wrap">
                        <div
                            class="mailerlite-modal-mask mailerlite-modal-mask-top"
                            aria-hidden="true"
                        ></div>
                        <iframe
                            title="Join Crosby's Crew newsletter signup"
                            src=move || mailer_lite_frame_src.get()
                            class="mailerlite-modal-frame"
                            prop:loading="eager"
                            allow="clipboard-write"
                        ></iframe>
                    </div>
                </div>
            </div>
        </Show>
        {characters_section()}
    }
}

/// The hero: Crosby's frame, the title artwork and the Amazon link.
fn hero_section() -> AnyView {
    view! {
        <section class="relative w-full overflow-hidden bg-[#d7e6ff]">
            <h1 class="sr-only">
                "Crosby's Cosmic Adventure, a children's picture book by Alice Foronda"
            </h1>
            <div class="page-shell relative z-10 pt-16 pb-10">
                <div class="flex flex-col lg:flex-row items-start justify-start gap-8 lg:gap-8">
                    <div class="w-full max-w-[21rem] lg:max-w-[26rem] shrink-0 mx-auto lg:mx-0 self-center lg:self-auto">
                        <img
                            src="/assets/Crosbyframe.png"
                            width="502"
                            height="497"
                            alt="Crosby the crocodile with his backpack under a starry night sky"
                            class="w-full h-auto object-contain"
                            fetchpriority="high"
                        />
                    </div>
                    // Welcome Section
                    <div class="max-w-xl">
                        <img
                            src="/assets/cosmic.jpeg"
                            alt="Crosby's Cosmic Adventure"
                            width="1280"
                            height="866"
                            class="hero-popup-image"
                        />
                    </div>
                </div>
                <div class="mt-6 flex w-full justify-center">
                    <a
                        href=AMAZON_URL
                        target="_blank"
                        rel="noopener noreferrer"
                        class="inline-flex items-center gap-2 rounded-xl border-2 border-[#352f47] px-8 py-3 text-sm font-black uppercase tracking-widest text-[#352f47] transition hover:bg-[#352f47] hover:text-white active:scale-95"
                    >
                        <span class="trim-text">"buy on amazon"</span>
                    </a>
                </div>
            </div>
        </section>
    }
    .into_any()
}

/// The green blob: the blurb, the cover and the buy button.
fn green_blob_section() -> AnyView {
    view! {
        <section class="relative w-full overflow-hidden bg-[#d7e6ff] pt-6 pb-8 sm:pt-3 sm:pb-10">
            <div
                class="page-shell green-blob-mask"
                style=format!("--green-blob-url: url({GREEN_BLOB_URL})")
            >
                <img
                    src="/assets/greenblob.png"
                    width="2331"
                    height="1329"
                    alt=""
                    aria-hidden="true"
                    class="green-blob-bg"
                    loading="lazy"
                />
                <div class="green-blob-content">
                    <div class="green-blob-col">
                        <h2 class="mt-2 flex justify-center sm:mt-4 lg:mt-6">
                            <img
                                src="/assets/joincrosby.png"
                                width="463"
                                height="71"
                                alt="Join Crosby and his pals"
                                class="w-full max-w-lg h-auto object-contain lg:max-w-xl"
                                loading="lazy"
                            />
                        </h2>
                        <div class="mt-3 flex justify-center">
                            <div class="relative w-full max-w-md lg:max-w-[30rem]">
                                <img
                                    src="/assets/creamblob.png"
                                    width="591"
                                    height="422"
                                    alt=""
                                    aria-hidden="true"
                                    class="w-full h-auto object-contain"
                                    decoding="async"
                                    loading="lazy"
                                />
                                <div class="pointer-events-none absolute inset-0 flex items-center justify-center px-6 sm:px-10">
                                    <p class="poppins-regular max-w-[34ch] text-center text-black blob-text leading-[1.35]">
                                        "Join Crosby, Carla the capybara, and Tank the turtle on an adventure of a lifetime!"
                                        <br />
                                        <br />
                                        "But even the best adventures can bring big feelings."
                                        <br />
                                        <br />
                                        "When misunderstandings pop up and self-doubt sneaks in, the \
                                         friends must find the courage to listen, speak up, and be there \
                                         for one another. A heartwarming story about friendship, bravery, \
                                         and believing in yourself."
                                    </p>
                                </div>
                            </div>
                        </div>
                    </div>
                    <div class="green-blob-col green-blob-col-right">
                        <div class="flex flex-col items-center gap-4">
                            <img
                                src="/assets/crosbycoverhome.png"
                                width="464"
                                height="456"
                                alt="Crosby's Cosmic Adventure book cover"
                                class="w-[85%] h-auto object-contain"
                                loading="lazy"
                            />
                            <BuyButtons class="mb-14 sm:mb-12 lg:mb-0" />
                        </div>
                    </div>
                </div>
            </div>
        </section>
    }
    .into_any()
}

/// Meet the characters, under falling stars.
fn characters_section() -> AnyView {
    view! {
        <section class="characters-section relative w-full overflow-hidden bg-blue-900 text-white">
            <div class="pointer-events-none absolute inset-0 opacity-80">
                {CHARACTER_STARS
                    .iter()
                    .map(|star| {
                        view! {
                            <span
                                class="home-falling-star"
                                style=format!(
                                    "left:{}; --size:{}; animation-duration:{}; animation-delay:{}; --rotate:{};",
                                    star.left,
                                    star.size,
                                    star.duration,
                                    star.delay,
                                    star.rotate,
                                )
                                aria-hidden="true"
                            >
                                <svg viewBox="0 0 100 100" aria-hidden="true" focusable="false">
                                    <polygon
                                        points="50,6 62,38 95,38 68,57 78,91 50,72 22,91 32,57 5,38 38,38"
                                        fill="white"
                                        stroke="white"
                                        stroke-width="6"
                                        stroke-linejoin="round"
                                        stroke-linecap="round"
                                    />
                                </svg>
                            </span>
                        }
                        .into_any()
                    })
                    .collect_view()}
            </div>
            <div class="page-shell relative z-10 py-16 sm:py-20">
                <h2 class="-mt-4 mb-10 flex justify-center sm:-mt-6">
                    <img
                        src="/assets/mtc.png"
                        width="1252"
                        height="199"
                        alt="Meet the characters"
                        class="w-full max-w-5xl h-auto object-contain"
                        decoding="async"
                        loading="lazy"
                    />
                </h2>
                <div class="grid items-stretch gap-8 sm:grid-cols-2 lg:grid-cols-3">
                    {CHARACTERS
                        .iter()
                        .map(|character| {
                            let (src, width, height) = character.image;
                            let accent = format!("color:{}", character.accent);
                            view! {
                                <article class="flex h-full flex-col rounded-3xl bg-white/10 p-6 backdrop-blur-sm shadow-[0_15px_40px_rgba(0,0,0,0.2)]">
                                    <div class="flex flex-col h-full">
                                        <img
                                            src=src
                                            width=width
                                            height=height
                                            alt=character.name
                                            class="mx-auto w-full max-w-xs h-auto object-contain mb-6"
                                            loading="lazy"
                                        />

                                        <div class="flex-1 flex flex-col">
                                            <h3 class="text-center text-2xl font-['Inter',_sans-serif] font-semibold tracking-tight">
                                                {character.name}
                                            </h3>
                                            <p
                                                class="mt-1 text-center text-sm font-semibold uppercase tracking-[0.12em]"
                                                style=accent.clone()
                                            >
                                                {character.role}
                                            </p>
                                            <p class="mt-4 text-center text-sm leading-relaxed text-[#ffe8f0]">
                                                {character.summary}
                                            </p>

                                            <div class="mt-5 grid gap-3 grid-cols-1">
                                                {character
                                                    .traits
                                                    .iter()
                                                    .map(|t| {
                                                        view! {
                                                            <div class="rounded-2xl bg-white/10 p-3 text-sm flex flex-col min-h-[5rem]">
                                                                <div
                                                                    class="text-[0.6875rem] font-semibold uppercase tracking-[0.2em]"
                                                                    style=accent.clone()
                                                                >
                                                                    {t.label}
                                                                </div>
                                                                <div class="mt-1 text-white/90 flex-1">{t.value}</div>
                                                            </div>
                                                        }
                                                        .into_any()
                                                    })
                                                    .collect_view()}
                                            </div>
                                        </div>
                                    </div>
                                </article>
                            }
                            .into_any()
                        })
                        .collect_view()}
                </div>
            </div>
        </section>
    }
    .into_any()
}
