//! The studio's price list, edited on the admin page and read from `/api/prices`.

use leptos::prelude::*;
use orders::api::PriceList;

#[derive(Clone, Copy)]
struct Prices(RwSignal<PriceList>);

/// The price list for this page: the defaults in the prerendered HTML and the first browser
/// render (so they match), then the saved list once it loads. Shared through context, so a page
/// and its order form load it once.
pub fn use_prices() -> RwSignal<PriceList> {
    if let Some(Prices(p)) = use_context::<Prices>() {
        return p;
    }
    let p = RwSignal::new(PriceList::default());
    provide_context(Prices(p));
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(r) = gloo_net::http::Request::get("/api/prices").send().await {
                if r.ok() {
                    if let Ok(list) = r.json::<PriceList>().await {
                        p.try_set(list);
                    }
                }
            }
        });
    });
    p
}
