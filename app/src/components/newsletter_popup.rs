//! The Crosby's Crew newsletter sign-up (MailerLite), on the book page: a "join" button that opens
//! the sign-up in a popup. Nothing loads from MailerLite until the button is pressed. Its styles
//! are in `styles/pages/home.css` (`.mailerlite-modal-*`).
use leptos::prelude::*;

#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
const MAILER_LITE_FORM_ID: &str = "QQryIS";

#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
fn mailer_lite_popup_url() -> String {
    format!("https://assets.mailerlite.com/jsonp/2261437/forms/{MAILER_LITE_FORM_ID}/content")
}

#[component]
pub fn NewsletterPopup() -> impl IntoView {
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

    // Sizes the frame for the window, and keeps Escape closing it. The frame (and so MailerLite)
    // is only added to the page once the popup is opened.
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        use leptos::ev;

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
        update_mailer_lite_frame_src();
        let resize = window_event_listener(ev::resize, move |_| update_mailer_lite_frame_src());
        let keydown = window_event_listener(ev::keydown, move |event| {
            if event.key() == "Escape" && is_mailer_lite_open.get_untracked() {
                set_mailer_lite_open.set(false);
            }
        });
        on_cleanup(move || {
            resize.remove();
            keydown.remove();
        });
    });

    view! {
        // relative, so it paints over the book page's pinned backdrop
        <div class="relative w-full bg-[#d7e6ff]">
            <div class="page-shell flex flex-col items-center gap-4 pb-12 text-center md:pb-16">
                <h2 class="fluid-text-2xl-3xl text-2xl font-black lowercase tracking-[0.04em] text-[#352f47] md:text-3xl">
                    "crosby's crew"
                </h2>
                <p class="max-w-xl text-[#4c465f]">
                    "News about Crosby and new books, by email. The sign-up form is MailerLite's, and it \
                     only loads when you open it."
                </p>
                <button
                    type="button"
                    class="creator-button"
                    aria-haspopup="dialog"
                    on:click=move |_| set_mailer_lite_open.set(true)
                >
                    "Join Crosby's Crew"
                </button>
            </div>
        </div>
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
    }
}
