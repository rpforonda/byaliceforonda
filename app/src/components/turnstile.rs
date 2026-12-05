//! Cloudflare Turnstile, the spam check in front of the Worker's public order endpoints.
//!
//! The prerendered page only has an empty placeholder. In the browser the component asks the
//! Worker for the site key (`GET /api/config`), adds Turnstile's script to the page the first
//! time a widget mounts (so pages without one never load it), and renders the widget explicitly
//! into the placeholder. The token it hands back goes with the request; Turnstile tokens work
//! once, so call [`TurnstileControl::reset`] after a request that didn't go through.
//!
//! ```ignore
//! let turnstile = TurnstileControl::new();
//! let token = RwSignal::new(String::new());
//! view! { <Turnstile on_token=move |t| token.set(t) control=turnstile /> }
//! // after a failed request: turnstile.reset();
//! ```

use leptos::prelude::*;

#[cfg(feature = "hydrate")]
const SCRIPT_URL: &str = "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit";
#[cfg(feature = "hydrate")]
const SCRIPT_ID: &str = "cf-turnstile-script";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnstileState {
    /// Fetching the site key or the script (also what the prerendered page shows).
    Loading,
    /// The widget is on the page.
    Ready,
    /// No site key (e.g. a static preview without the Worker) or the script didn't load:
    /// requests can't be sent from this page right now.
    Unavailable,
}

/// A handle to one widget: its state, and a way to reset it.
#[derive(Clone, Copy)]
pub struct TurnstileControl {
    #[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
    widget_id: RwSignal<Option<String>>,
    state: RwSignal<TurnstileState>,
}

impl Default for TurnstileControl {
    fn default() -> Self {
        Self::new()
    }
}

impl TurnstileControl {
    pub fn new() -> Self {
        Self {
            widget_id: RwSignal::new(None),
            state: RwSignal::new(TurnstileState::Loading),
        }
    }

    /// The widget's state (tracked).
    pub fn state(&self) -> TurnstileState {
        self.state.get()
    }

    /// The widget's state (untracked).
    pub fn state_untracked(&self) -> TurnstileState {
        self.state.get_untracked()
    }

    /// Clears the current token and asks Turnstile for a fresh one. The widget's `on_token`
    /// gets the new token when it's ready.
    pub fn reset(&self) {
        #[cfg(feature = "hydrate")]
        if let Some(id) = self.widget_id.get_untracked() {
            js::call("reset", &id);
        }
    }
}

/// The Turnstile widget. `on_token` gets each new token, and an empty string when the token
/// expires or the check fails. `fallback` shows instead of the widget when Turnstile can't be
/// used here (a short note by default).
#[component]
pub fn Turnstile(
    #[prop(into)] on_token: Callback<String>,
    /// The form's action, one of [`orders::turnstile_action`]; the Worker checks it.
    action: &'static str,
    #[prop(optional)] control: Option<TurnstileControl>,
    #[prop(optional, into)] fallback: Option<ViewFn>,
    /// The container's id, e.g. for an error message to point at.
    #[prop(optional, into)]
    id: Option<String>,
) -> impl IntoView {
    let control = control.unwrap_or_default();
    let state = control.state;
    let placeholder = NodeRef::<leptos::html::Div>::new();
    let _ = (on_token, action);

    #[cfg(feature = "hydrate")]
    {
        let started = StoredValue::new(false);
        Effect::new(move |_| {
            let Some(el) = placeholder.get() else { return };
            if started.get_value() {
                return;
            }
            started.set_value(true);
            let el: web_sys::HtmlElement = el.into();
            wasm_bindgen_futures::spawn_local(async move {
                let ok = js::mount(el, control, on_token, action).await;
                if !ok {
                    let _ = state.try_set(TurnstileState::Unavailable);
                }
            });
        });
        on_cleanup(move || {
            if let Some(Some(id)) = control.widget_id.try_get_untracked() {
                js::call("remove", &id);
            }
        });
    }

    let fallback = fallback.unwrap_or_else(|| {
        ViewFn::from(|| {
            view! {
                <p class="text-sm">"The spam check couldn't load, so this can't be sent from here right now."</p>
            }
        })
    });

    view! {
        <div id=id class="turnstile">
            <div node_ref=placeholder class="turnstile-widget"></div>
            {move || match state.get() {
                TurnstileState::Loading => Some(view! { <p class="text-sm opacity-80">"Loading the spam check…"</p> }.into_any()),
                TurnstileState::Ready => None,
                TurnstileState::Unavailable => Some(fallback.run()),
            }}
        </div>
    }
}

#[cfg(feature = "hydrate")]
mod js {
    use super::{SCRIPT_ID, SCRIPT_URL, TurnstileControl, TurnstileState};
    use js_sys::{Function, Object, Reflect};
    use leptos::prelude::*;
    use orders::api::PublicConfig;
    use wasm_bindgen::{JsCast, JsValue, closure::Closure};

    fn turnstile() -> Option<Object> {
        Reflect::get(&window(), &JsValue::from_str("turnstile"))
            .ok()
            .and_then(|v| v.dyn_into::<Object>().ok())
    }

    /// `window.turnstile[method](widget_id)`, if Turnstile is loaded.
    pub fn call(method: &str, widget_id: &str) {
        let Some(t) = turnstile() else { return };
        if let Ok(f) =
            Reflect::get(&t, &JsValue::from_str(method)).and_then(|f| f.dyn_into::<Function>())
        {
            let _ = f.call1(&t, &JsValue::from_str(widget_id));
        }
    }

    async fn site_key() -> Option<String> {
        let resp = gloo_net::http::Request::get("/api/config")
            .send()
            .await
            .ok()?;
        if !resp.ok() {
            return None;
        }
        let config: PublicConfig = resp.json().await.ok()?;
        (!config.turnstile_site_key.trim().is_empty()).then_some(config.turnstile_site_key)
    }

    /// Adds the script once per page, then waits (up to 15 s) for `window.turnstile`.
    async fn load_script() -> Option<Object> {
        if let Some(t) = turnstile() {
            return Some(t);
        }
        let document = document();
        if document.get_element_by_id(SCRIPT_ID).is_none() {
            let script = document.create_element("script").ok()?;
            script.set_id(SCRIPT_ID);
            let _ = script.set_attribute("src", SCRIPT_URL);
            let _ = script.set_attribute("async", "");
            let _ = script.set_attribute("defer", "");
            // a failed load is marked so every widget waiting for it gives up at once
            let failed = Closure::<dyn Fn()>::new(|| {
                if let Some(s) = leptos::prelude::document().get_element_by_id(SCRIPT_ID) {
                    let _ = s.set_attribute("data-failed", "");
                }
            });
            let _ =
                script.add_event_listener_with_callback("error", failed.as_ref().unchecked_ref());
            failed.forget();
            document.head()?.append_child(&script).ok()?;
        }
        for _ in 0..150 {
            if let Some(t) = turnstile() {
                return Some(t);
            }
            if document
                .get_element_by_id(SCRIPT_ID)
                .is_some_and(|s| s.has_attribute("data-failed"))
            {
                return None;
            }
            gloo_timers::future::TimeoutFuture::new(100).await;
        }
        None
    }

    /// Fetches the site key, loads the script and renders the widget into `el`. Returns false
    /// when Turnstile can't be used.
    pub async fn mount(
        el: web_sys::HtmlElement,
        control: TurnstileControl,
        on_token: Callback<String>,
        action: &'static str,
    ) -> bool {
        let Some(key) = site_key().await else {
            return false;
        };
        let Some(t) = load_script().await else {
            return false;
        };
        // the component may have gone while we waited
        if control.state.try_get_untracked().is_none() || !el.is_connected() {
            return true;
        }

        // Turnstile calls these until the widget is removed (on_cleanup), so they live as long
        // as the page; one widget per form keeps that small.
        let send = move |token: String| {
            if control.state.try_get_untracked().is_some() {
                on_token.run(token);
            }
        };
        let got = Closure::<dyn Fn(JsValue)>::new(move |token: JsValue| {
            send(token.as_string().unwrap_or_default())
        });
        let expired = Closure::<dyn Fn()>::new(move || send(String::new()));
        let failed = Closure::<dyn Fn()>::new(move || send(String::new()));

        let options = Object::new();
        let set = |k: &str, v: &JsValue| {
            let _ = Reflect::set(&options, &JsValue::from_str(k), v);
        };
        set("sitekey", &JsValue::from_str(&key));
        set("theme", &JsValue::from_str("light"));
        set("action", &JsValue::from_str(action));
        set("callback", got.as_ref());
        set("expired-callback", expired.as_ref());
        set("error-callback", failed.as_ref());
        got.forget();
        expired.forget();
        failed.forget();

        let Ok(render) =
            Reflect::get(&t, &JsValue::from_str("render")).and_then(|f| f.dyn_into::<Function>())
        else {
            return false;
        };
        match render.call2(&t, &el, &options) {
            Ok(id) => {
                let id = id.as_string().unwrap_or_default();
                let _ = control.widget_id.try_set((!id.is_empty()).then_some(id));
                let _ = control.state.try_set(TurnstileState::Ready);
                true
            }
            Err(_) => false,
        }
    }
}
