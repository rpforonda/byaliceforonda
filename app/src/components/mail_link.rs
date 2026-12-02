//! The Hoksi Haus email link. Ported from `src/lib/hoksi/MailLink.svelte`.
//!
//! The prerendered HTML only says "hoksihaus at gmail.com". The mailto: is put on the link when
//! someone points at, focuses or taps it, so bots reading the page find no name@domain.

use crate::hoksi::{EMAIL_DOMAIN, EMAIL_USER};
use leptos::prelude::*;

#[cfg(feature = "hydrate")]
fn mailto() -> String {
    format!("mailto:{EMAIL_USER}@{EMAIL_DOMAIN}")
}

#[component]
pub fn MailLink(#[prop(optional, into)] class: String) -> impl IntoView {
    let link = NodeRef::<leptos::html::A>::new();

    // set on the element directly, so a click straight after focus already follows the mailto:
    let reveal = move || {
        #[cfg(feature = "hydrate")]
        if let Some(a) = link.get_untracked() {
            let _ = a.set_attribute("href", &mailto());
        }
    };

    let handle_click = move |event: leptos::ev::MouseEvent| {
        #[cfg(feature = "hydrate")]
        {
            // nothing revealed the link first (unusual): open mail directly
            if link
                .get_untracked()
                .and_then(|a| a.get_attribute("href"))
                .as_deref()
                == Some("#")
            {
                event.prevent_default();
                let _ = window().location().set_href(&mailto());
            }
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = event;
    };

    // "#" is only a placeholder: reveal() swaps in the mailto: before any click goes through
    view! {
        <a
            node_ref=link
            href="#"
            class=class
            on:pointerenter=move |_| reveal()
            on:pointerdown=move |_| reveal()
            on:focus=move |_| reveal()
            on:click=handle_click
        >
            {format!("{EMAIL_USER} at {EMAIL_DOMAIN}")}
        </a>
    }
}
