//! The Hoksi Haus gallery manager.

use super::*;

/// One photo on the gallery form. Its title and description have their own signals, so typing
/// doesn't redraw the list.
#[derive(Clone)]
pub(super) struct GalleryRow {
    pub(super) key: u64,
    pub(super) src: String,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) title: RwSignal<String>,
    pub(super) alt: RwSignal<String>,
}

/// The Hoksi Haus gallery: upload, describe, reorder and remove photos.
#[component]
pub(super) fn AdminGallery(ctx: Ctx) -> impl IntoView {
    use orders::api::GalleryPhoto;

    let rows = RwSignal::new(Vec::<GalleryRow>::new());
    let next_key = StoredValue::new(0u64);
    let state = RwSignal::new(FormLoad::Closed);
    let busy = RwSignal::new(false);
    let message = RwSignal::new(String::new());

    let row_of = move |p: GalleryPhoto| {
        let key = next_key.get_value();
        next_key.set_value(key + 1);
        GalleryRow {
            key,
            src: p.src,
            width: p.width,
            height: p.height,
            title: RwSignal::new(p.title),
            alt: RwSignal::new(p.alt),
        }
    };
    let fill = move |list: Vec<GalleryPhoto>| rows.set(list.into_iter().map(row_of).collect());

    let load = move || {
        if !state.get_untracked().wants_load() {
            return;
        }
        state.set(FormLoad::Loading);
        #[cfg(feature = "hydrate")]
        net::load_gallery(ctx, fill, state, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (fill, ctx);
    };

    let shift = move |key: u64, by: isize| {
        rows.update(|r| {
            let Some(i) = r.iter().position(|x| x.key == key) else {
                return;
            };
            let Some(j) = i.checked_add_signed(by).filter(|&j| j < r.len()) else {
                return;
            };
            r.swap(i, j);
        });
    };
    let remove = move |key: u64| rows.update(|r| r.retain(|x| x.key != key));

    let add_files = move |ev: leptos::ev::Event| {
        #[cfg(feature = "hydrate")]
        {
            use wasm_bindgen::JsCast;
            let Some(input) = ev
                .target()
                .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok())
            else {
                return;
            };
            let files: Vec<web_sys::File> = input
                .files()
                .map(|list| (0..list.length()).filter_map(|i| list.get(i)).collect())
                .unwrap_or_default();
            input.set_value("");
            if files.is_empty() || busy.get_untracked() {
                return;
            }
            use orders::api::MAX_GALLERY_PHOTOS;
            let room = MAX_GALLERY_PHOTOS.saturating_sub(rows.with_untracked(Vec::len));
            if files.len() > room {
                message.set(format!(
                    "The gallery holds at most {MAX_GALLERY_PHOTOS} photos. Remove some first."
                ));
                return;
            }
            net::upload_gallery_photos(
                ctx,
                files,
                move |p| rows.update(|r| r.push(row_of(p))),
                busy,
                message,
            );
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = ev;
    };

    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if state.get_untracked() != FormLoad::Ready {
            return;
        }
        let list: Vec<GalleryPhoto> = rows.with_untracked(|r| {
            r.iter()
                .map(|x| GalleryPhoto {
                    src: x.src.clone(),
                    title: x.title.get_untracked().trim().to_string(),
                    alt: x.alt.get_untracked().trim().to_string(),
                    width: x.width,
                    height: x.height,
                })
                .collect()
        });
        let problems: Vec<String> = list
            .iter()
            .enumerate()
            .flat_map(|(i, p)| p.problems(i + 1))
            .collect();
        if !problems.is_empty() {
            message.set(problems.join(" "));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::save_gallery(ctx, list, fill, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = list;
    };

    view! {
        <details class="hoksi-card mt-4 p-3 md:p-4" on:toggle=move |_| load()>
            <summary class="cursor-pointer text-lg font-black lowercase">"gallery photos"</summary>
            <form class="mt-2" on:submit=save>
                <p class="text-xs">
                    "The \"recent work\" photos on the Hoksi Haus page, in this order, and the first three on the home page. Uploads are resized and saved as WebP (JPEG on browsers that can't make WebP) in this browser, which also drops the photo's location data. Nothing changes on the site until you save; photos you remove are deleted then."
                </p>
                <ol class="mt-3 grid gap-3">
                    <For each=move || rows.get() key=|r| r.key let:row>
                        {
                            let key = row.key;
                            let n = move || {
                                rows.with(|r| r.iter().position(|x| x.key == key).map_or(0, |i| i + 1))
                            };
                            let title_id = format!("gallery-title-{key}");
                            let alt_id = format!("gallery-alt-{key}");
                            view! {
                                <li class="flex flex-wrap items-start gap-3 rounded-xl border-2 border-[#3c1f08]/20 p-2">
                                    <img
                                        src=row.src.clone()
                                        alt=""
                                        width=row.width.to_string()
                                        height=row.height.to_string()
                                        class="h-20 w-auto max-w-32 rounded-lg object-contain"
                                        loading="lazy"
                                    />
                                    <div class="min-w-48 flex-1">
                                        <label for=title_id.clone() class="block text-sm font-bold">
                                            {move || format!("Photo {} title", n())}
                                        </label>
                                        <input
                                            id=title_id
                                            type="text"
                                            maxlength="80"
                                            class="order-input mt-1"
                                            prop:value=move || row.title.get()
                                            on:input=move |ev| row.title.set(event_target_value(&ev))
                                        />
                                        <label for=alt_id.clone() class="mt-2 block text-sm font-bold">
                                            "What it shows (for screen readers)"
                                        </label>
                                        <textarea
                                            id=alt_id
                                            rows="2"
                                            maxlength="600"
                                            class="order-input mt-1"
                                            prop:value=move || row.alt.get()
                                            on:input=move |ev| row.alt.set(event_target_value(&ev))
                                        ></textarea>
                                    </div>
                                    <div class="flex flex-col gap-1">
                                        <button
                                            type="button"
                                            class="order-button-outline compact"
                                            aria-label=move || format!("Move photo {} up", n())
                                            on:click=move |_| shift(key, -1)
                                        >
                                            "↑"
                                        </button>
                                        <button
                                            type="button"
                                            class="order-button-outline compact"
                                            aria-label=move || format!("Move photo {} down", n())
                                            on:click=move |_| shift(key, 1)
                                        >
                                            "↓"
                                        </button>
                                        <button
                                            type="button"
                                            class="order-button-outline compact"
                                            aria-label=move || format!("Remove photo {}", n())
                                            on:click=move |_| remove(key)
                                        >
                                            "remove"
                                        </button>
                                    </div>
                                </li>
                            }
                        }
                    </For>
                </ol>
                <div class="mt-3 flex flex-wrap items-center gap-3">
                    <label class="order-button-outline compact cursor-pointer">
                        "add photos"
                        <input
                            type="file"
                            accept="image/*"
                            multiple
                            class="sr-only"
                            prop:disabled=move || busy.get() || state.get() != FormLoad::Ready
                            on:change=add_files
                        />
                    </label>
                    <button
                        type="submit"
                        class="hoksi-button compact"
                        prop:disabled=move || busy.get() || state.get() != FormLoad::Ready
                    >
                        "save gallery"
                    </button>
                    <RetryLoad state=state load=load />
                    <p class="text-sm font-semibold" role="status" aria-live="polite">
                        {move || message.get()}
                    </p>
                </div>
            </form>
        </details>
    }
}
