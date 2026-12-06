//! The studio's filament types and the colours in stock, edited on the admin page and read from
//! `/api/filaments` (which leaves out what's out of stock).

use leptos::prelude::*;
use orders::filament::FilamentList;

#[derive(Clone, Copy)]
struct Filaments(RwSignal<FilamentList>);

/// The filaments in stock: empty in the prerendered HTML and the first browser render (so they
/// match), then the saved list once it loads. Shared through context, so it loads once a page.
pub fn use_filaments() -> RwSignal<FilamentList> {
    if let Some(Filaments(f)) = use_context::<Filaments>() {
        return f;
    }
    let f = RwSignal::new(FilamentList::default());
    provide_context(Filaments(f));
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(r) = gloo_net::http::Request::get("/api/filaments").send().await
                && r.ok()
                && let Ok(list) = r.json::<FilamentList>().await
            {
                f.try_set(list);
            }
        });
    });
    f
}
