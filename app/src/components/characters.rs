//! Meet the characters (Crosby, Carla and Tank) under falling stars, on the book page. Moved from
//! the home page; its styles are in `styles/pages/home.css` (`.characters-section`,
//! `.home-falling-star`).
use leptos::prelude::*;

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
        image: ("/assets/crosbygreen.webp", 481, 519),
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
        image: ("/assets/carlapink.webp", 488, 512),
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
        image: ("/assets/tankyellow.webp", 485, 515),
    },
];

/// Meet the characters, under falling stars. A `div`, so it can sit inside a page section.
#[component]
pub fn Characters() -> impl IntoView {
    view! {
        <div class="characters-section relative w-full overflow-hidden bg-blue-900 text-white">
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
                        src="/assets/mtc.webp"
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
        </div>
    }
    .into_any()
}
