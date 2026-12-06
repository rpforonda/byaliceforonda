//! A proof image that is fetched with `fetch` and shown through a `blob:` object URL.
//!
//! The customer's status token travels only in the `x-order-token` header, never in an `<img src>`
//! URL (which would end up in history, logs and `Referer`). The admin page uses the same
//! component without a token; Cloudflare Access cookies go along same-origin.
//! The object URL is revoked when the component is removed.

use leptos::prelude::*;

/// `src`: the API URL of the image. `token`: sent as `x-order-token` when present.
#[component]
pub fn ProofImage(
    src: String,
    #[prop(optional, into)] token: Option<String>,
    #[prop(into)] alt: String,
    #[prop(optional, into)] class: String,
) -> impl IntoView {
    // None: loading; Some(Ok(url)): the blob URL; Some(Err(())): failed.
    let url: RwSignal<Option<Result<String, ()>>> = RwSignal::new(None);

    #[cfg(feature = "hydrate")]
    {
        use std::sync::{Arc, Mutex};
        // (component removed?, object URL to revoke)
        let owned: Arc<Mutex<(bool, Option<String>)>> = Arc::new(Mutex::new((false, None)));
        let for_task = owned.clone();
        leptos::task::spawn_local(async move {
            let result = fetch_object_url(&src, token.as_deref()).await;
            let mut guard = for_task.lock().unwrap();
            match result {
                Ok(object_url) => {
                    if guard.0 {
                        let _ = web_sys::Url::revoke_object_url(&object_url);
                    } else {
                        guard.1 = Some(object_url.clone());
                        url.try_set(Some(Ok(object_url)));
                    }
                }
                Err(()) => {
                    url.try_set(Some(Err(())));
                }
            }
        });
        on_cleanup(move || {
            let mut guard = owned.lock().unwrap();
            guard.0 = true;
            if let Some(object_url) = guard.1.take() {
                let _ = web_sys::Url::revoke_object_url(&object_url);
            }
        });
    }
    #[cfg(not(feature = "hydrate"))]
    let _ = (&src, &token);

    let placeholder = "proof-placeholder flex aspect-[4/3] w-full items-center justify-center rounded-xl bg-[#3c1f08]/5 p-4 text-center text-sm font-semibold";
    move || match url.get() {
        Some(Ok(u)) => view! { <img src=u alt=alt.clone() class=class.clone() /> }.into_any(),
        Some(Err(())) => view! {
            <p class=placeholder>{format!("Couldn't load the image ({}).", alt)}</p>
        }
        .into_any(),
        None => view! {
            <p class=placeholder>{format!("Loading the image ({})…", alt)}</p>
        }
        .into_any(),
    }
}

/// Wraps image bytes in a `Blob` of the given type and returns an object URL for it.
#[cfg(feature = "hydrate")]
pub fn object_url_from_bytes(bytes: &[u8], content_type: &str) -> Option<String> {
    let array = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::of1(&array);
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(content_type);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

#[cfg(feature = "hydrate")]
async fn fetch_object_url(src: &str, token: Option<&str>) -> Result<String, ()> {
    let mut request = gloo_net::http::Request::get(src);
    if let Some(token) = token {
        request = request.header("x-order-token", token);
    }
    let response = request.send().await.map_err(|_| ())?;
    if !response.ok() {
        return Err(());
    }
    let content_type = response
        .headers()
        .get("content-type")
        .unwrap_or_else(|| "image/jpeg".to_string());
    let bytes = response.binary().await.map_err(|_| ())?;
    object_url_from_bytes(&bytes, &content_type).ok_or(())
}
