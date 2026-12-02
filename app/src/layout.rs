//! Header, navigation and footer around every page. Ported from `src/routes/+layout.svelte`.

use leptos::prelude::*;

/// The main nav, also listed in the footer. Freebies and Cosmic Dash are linked from /book.
const NAV: [(&str, &str); 6] = [
    ("/", "home"),
    ("/about", "about"),
    ("/collaborate", "collaborate"),
    ("/media-kit", "media kit"),
    ("/book", "book"),
    ("/hoksi-haus", "hoksi haus"),
];

/// Copyright year, fixed at build time (the page is prerendered). The browser updates it on
/// hydration, as `new Date().getFullYear()` did.
fn year() -> i32 {
    #[cfg(feature = "hydrate")]
    {
        js_sys::Date::new_0().get_full_year() as i32
    }
    #[cfg(not(feature = "hydrate"))]
    {
        option_env!("SITE_BUILD_YEAR")
            .and_then(|y| y.parse().ok())
            .unwrap_or(2026)
    }
}

#[component]
pub fn Shell(children: Children) -> impl IntoView {
    let (menu_open, set_menu_open) = signal(false);
    let menu_button = NodeRef::<leptos::html::Button>::new();
    let menu_panel = NodeRef::<leptos::html::Div>::new();
    let main_ref = NodeRef::<leptos::html::Main>::new();

    #[cfg(feature = "hydrate")]
    {
        use leptos::ev;
        use wasm_bindgen::JsCast;
        // close the mobile menu on an outside click or Escape
        let _ = window_event_listener(ev::click, move |e| {
            if !menu_open.get_untracked() {
                return;
            }
            let Some(target) = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok()) else {
                return;
            };
            let inside =
                |el: Option<web_sys::Element>| el.is_some_and(|el| el.contains(Some(&target)));
            if inside(menu_button.get_untracked().map(Into::into))
                || inside(menu_panel.get_untracked().map(Into::into))
            {
                return;
            }
            set_menu_open.set(false);
        });
        let _ = window_event_listener(ev::keydown, move |e| {
            if e.key() == "Escape" && menu_open.get_untracked() {
                set_menu_open.set(false);
                if let Some(b) = menu_button.get_untracked() {
                    let _ = b.focus();
                }
            }
        });
        sticky::fit_sections(main_ref);
    }

    view! {
        <div class="min-h-screen bg-[#d7e6ff] text-gray-900 flex flex-col" style="font-family: 'Nunito', sans-serif;">
            <a href="#main-content" class="sr-only focus:not-sr-only focus:absolute focus:z-50 focus:left-4 focus:top-4 focus:rounded-md focus:bg-rose-600 focus:px-4 focus:py-2 focus:text-white focus:shadow-lg focus:outline-none focus:ring-2 focus:ring-rose-600 focus:ring-offset-2">
                "Skip to main content"
            </a>
            <header class="relative md:fixed md:top-0 left-0 right-0 z-50">
                <div class="bg-white">
                    <div class="page-shell relative flex items-center justify-between gap-3 py-5 md:block">
                        <div class="flex items-center justify-start md:justify-center gap-3">
                            <a href="/" class="header-logo-link flex w-fit select-none items-center gap-3 leading-none" aria-label="Alice Foronda, go to home">
                                <img src="/assets/alice_logopink.jpg" alt="" width="128" height="128" class="block h-12 w-12 rounded-full md:h-16 md:w-16" />
                                <span class="text-lg font-black lowercase tracking-[0.06em] text-[#352f47] md:text-2xl" aria-hidden="true">"alice foronda"</span>
                            </a>
                        </div>
                        <div class="flex flex-shrink-0 items-center gap-3 md:absolute md:right-6 md:top-1/2 md:-translate-y-1/2">
                            <div class="relative md:hidden">
                                <button
                                    class="inline-flex items-center rounded-md bg-rose-600 px-2.5 py-1.5 text-xs font-semibold text-white shadow-sm hover:bg-rose-700 focus:outline-none focus-visible:ring-2 focus-visible:ring-rose-600 focus-visible:ring-offset-2 sm:px-3 sm:py-2 sm:text-sm"
                                    type="button"
                                    on:click=move |_| set_menu_open.update(|o| *o = !*o)
                                    aria-expanded=move || if menu_open.get() { "true" } else { "false" }
                                    aria-controls="mobile-menu"
                                    aria-label="Toggle navigation menu"
                                    node_ref=menu_button
                                >
                                    <span class="trim-text">"Menu"</span>
                                </button>
                                <Show when=move || menu_open.get()>
                                    <div id="mobile-menu" class="absolute right-0 mt-2 w-44 rounded-md border border-pink-200 bg-white py-2 text-gray-800 shadow-xl z-50" role="menu" node_ref=menu_panel>
                                        {NAV.iter().map(|(href, label)| view! {
                                            <a class="block px-4 py-2 text-sm font-semibold lowercase hover:bg-[#d7e6ff]" href=*href on:click=move |_| set_menu_open.set(false)>
                                                {*label}
                                            </a>
                                        }).collect_view()}
                                    </div>
                                </Show>
                            </div>
                        </div>
                    </div>
                </div>
                <div class="bg-[#352f47] text-white">
                    <div class="page-shell">
                        <nav class="hidden justify-center gap-8 py-4 text-sm md:flex">
                            {NAV.iter().map(|(href, label)| view! {
                                <a class="font-semibold lowercase tracking-[0.05em] transition hover:text-pink-200" href=*href>{*label}</a>
                            }).collect_view()}
                        </nav>
                    </div>
                </div>
            </header>
            // overflow-x: clip, not hidden: hidden would make <main> a scroll container, and the
            // stacked sections (styles/app.css) would stick inside it instead of the page
            <main node_ref=main_ref id="main-content" class="flex-1 overflow-x-clip pt-0 pb-0 md:pt-36 lg:pt-40">
                {children()}
            </main>
            <footer class="relative left-0 right-0 overflow-hidden text-center text-sm">
                <div class="relative h-24 bg-[#d7e6ff]">
                    <div class="absolute inset-x-0 bottom-0 h-10 bg-[#c4d7f6]"></div>
                    <div class="absolute left-1/2 bottom-[.1rem] z-20 -translate-x-1/2">
                        <span class="inline-flex items-center justify-center rounded-full bg-[#c4d7f6] p-2">
                            <img src="/assets/alice_logopink.jpg" alt="Alice Foronda logo featuring the author" width="160" class="h-20 w-20 rounded-full object-cover" loading="lazy" />
                        </span>
                    </div>
                </div>
                <div class="relative border-t border-pink-200 bg-stone-800 text-white">
                    <div class="flex justify-center pt-3 pb-4">
                        <img src="/assets/al_wordm_white.png" alt="Alice Foronda wordmark" width="320" class="h-6 w-auto md:h-8" loading="lazy" />
                    </div>
                    <div class="page-shell flex flex-col items-center gap-3 pb-6 text-pink-200">
                        <div class="flex items-center gap-4">
                            <a href="https://instagram.com/byaliceforonda" target="_blank" rel="noopener noreferrer" aria-label="Visit Alice Foronda on Instagram" class="flex h-10 w-10 items-center justify-center">
                                <img src="/assets/whiteig.png" alt="Instagram" width="80" class="h-10 w-10 cursor-pointer object-contain" loading="lazy" />
                            </a>
                            <a href="https://www.tiktok.com/@catchupwithalice" target="_blank" rel="noopener noreferrer" aria-label="Visit Alice Foronda on TikTok" class="flex h-10 w-10 items-center justify-center">
                                <img src="/assets/tiktok.png" alt="TikTok" width="130" class="h-10 w-10 cursor-pointer object-cover" loading="lazy" />
                            </a>
                        </div>
                        <nav aria-label="Footer" class="flex flex-wrap justify-center gap-x-5 gap-y-2 text-sm">
                            {NAV.iter().map(|(href, label)| view! {
                                <a class="font-semibold lowercase tracking-[0.05em] hover:text-white" href=*href>{*label}</a>
                            }).collect_view()}
                        </nav>
                        <span>
                            "© " {year} " Alice Foronda. All rights reserved. This site sets no cookies and uses no analytics. "
                            <a href="/privacy" class="font-semibold underline underline-offset-2 hover:text-white">"Privacy"</a>
                        </span>
                    </div>
                </div>
            </footer>
        </div>
    }
}

#[cfg(feature = "hydrate")]
mod sticky {
    //! Stacked sections (styles/app.css): a section taller than the screen would have its bottom
    //! covered before anyone saw it, so it gets --overflow, how much taller it is, and sticks that
    //! much higher. Measured again when a section or the window resizes, and when the page changes.
    use leptos::prelude::*;
    use wasm_bindgen::{JsCast, closure::Closure};

    pub fn fit_sections(main_ref: NodeRef<leptos::html::Main>) {
        Effect::new(move |_| {
            let Some(main) = main_ref.get() else { return };
            let main: web_sys::HtmlElement = main.into();
            let fit = {
                let main = main.clone();
                move || {
                    let win = window();
                    let header = win
                        .get_computed_style(&main)
                        .ok()
                        .flatten()
                        .and_then(|s| s.get_property_value("--header").ok())
                        .and_then(|v| v.trim().trim_end_matches("px").parse::<f64>().ok())
                        .unwrap_or(0.0);
                    let inner = win
                        .inner_height()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    if let Ok(list) = main.query_selector_all(":scope > section") {
                        for i in 0..list.length() {
                            if let Some(s) = list
                                .item(i)
                                .and_then(|n| n.dyn_into::<web_sys::HtmlElement>().ok())
                            {
                                let overflow =
                                    (s.offset_height() as f64 - (inner - header)).max(0.0);
                                let _ = s
                                    .style()
                                    .set_property("--overflow", &format!("{overflow}px"));
                            }
                        }
                    }
                }
            };
            let fit_cb = Closure::<dyn Fn()>::new(fit.clone());
            let resizes = web_sys::ResizeObserver::new(fit_cb.as_ref().unchecked_ref()).ok();
            let observe = {
                let main = main.clone();
                let resizes = resizes.clone();
                move || {
                    let Some(r) = &resizes else { return };
                    r.disconnect();
                    if let Ok(list) = main.query_selector_all(":scope > section") {
                        for i in 0..list.length() {
                            if let Some(el) = list
                                .item(i)
                                .and_then(|n| n.dyn_into::<web_sys::Element>().ok())
                            {
                                r.observe(&el);
                            }
                        }
                    }
                }
            };
            observe();
            let observe_cb = Closure::<dyn Fn()>::new(observe);
            if let Ok(mo) = web_sys::MutationObserver::new(observe_cb.as_ref().unchecked_ref()) {
                let init = web_sys::MutationObserverInit::new();
                init.set_child_list(true);
                let _ = mo.observe_with_options(&main, &init);
            }
            let _ = window()
                .add_event_listener_with_callback("resize", fit_cb.as_ref().unchecked_ref());
            // these live as long as the page; the layout never unmounts
            fit_cb.forget();
            observe_cb.forget();
        });
    }
}
