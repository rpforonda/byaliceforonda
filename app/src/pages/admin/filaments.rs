//! The studio's filament types and colours on hand, offered on the 3D print order form.

use super::*;
use orders::filament::{FilamentColor, FilamentList, FilamentType};

/// The filament types a new list starts with, before anything is saved.
const STARTER_TYPES: [&str; 3] = ["PLA", "PETG", "TPU"];
/// The swatch a new colour starts with.
const NEW_SWATCH: &str = "#808080";

/// One colour as it's being edited.
#[derive(Clone, Copy)]
struct ColorEdit {
    key: u64,
    name: RwSignal<String>,
    hex: RwSignal<String>,
    in_stock: RwSignal<bool>,
}

/// One filament type as it's being edited.
#[derive(Clone, Copy)]
struct TypeEdit {
    key: u64,
    name: RwSignal<String>,
    colors: RwSignal<Vec<ColorEdit>>,
}

/// Hands out keys, so the lists keep each row's inputs (and focus) while rows come and go.
#[derive(Clone, Copy)]
struct Keys(StoredValue<u64>);

impl Keys {
    fn next(self) -> u64 {
        self.0.update_value(|k| *k += 1);
        self.0.get_value()
    }

    fn color(self, c: &FilamentColor) -> ColorEdit {
        ColorEdit {
            key: self.next(),
            name: RwSignal::new(c.name.clone()),
            hex: RwSignal::new(c.hex.clone()),
            in_stock: RwSignal::new(c.in_stock),
        }
    }

    fn kind(self, t: &FilamentType) -> TypeEdit {
        TypeEdit {
            key: self.next(),
            name: RwSignal::new(t.name.clone()),
            colors: RwSignal::new(t.colors.iter().map(|c| self.color(c)).collect()),
        }
    }
}

/// The list as typed, ready to check and save.
fn collect(types: &[TypeEdit]) -> FilamentList {
    FilamentList {
        types: types
            .iter()
            .map(|t| FilamentType {
                name: t.name.get_untracked(),
                colors: t.colors.with_untracked(|cs| {
                    cs.iter()
                        .map(|c| FilamentColor {
                            name: c.name.get_untracked(),
                            hex: c.hex.get_untracked(),
                            in_stock: c.in_stock.get_untracked(),
                        })
                        .collect()
                }),
            })
            .collect(),
    }
    .tidy()
}

/// Filament types and their colours: the 3D print order form offers the colours in stock,
/// grouped by type.
#[component]
pub(super) fn AdminFilaments(ctx: Ctx) -> impl IntoView {
    let keys = Keys(StoredValue::new(0));
    let types = RwSignal::new(Vec::<TypeEdit>::new());
    let state = RwSignal::new(FormLoad::Closed);
    let busy = RwSignal::new(false);
    let message = RwSignal::new(String::new());

    let fill = move |list: &FilamentList| {
        let rows: Vec<TypeEdit> = if list.types.is_empty() {
            STARTER_TYPES
                .iter()
                .map(|n| {
                    keys.kind(&FilamentType {
                        name: (*n).to_string(),
                        colors: Vec::new(),
                    })
                })
                .collect()
        } else {
            list.types.iter().map(|t| keys.kind(t)).collect()
        };
        types.set(rows);
    };

    let load = move || {
        if !state.get_untracked().wants_load() {
            return;
        }
        state.set(FormLoad::Loading);
        #[cfg(feature = "hydrate")]
        net::load_filaments(ctx, fill, state, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (fill, ctx);
    };

    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if state.get_untracked() != FormLoad::Ready {
            return;
        }
        let list = types.with_untracked(|t| collect(t));
        let problems = list.validate();
        if !problems.is_empty() {
            message.set(problems.join(" "));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::save_filaments(ctx, list, fill, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = list;
    };

    let add_type = move |_| {
        types.update(|t| {
            t.push(keys.kind(&FilamentType::default()));
        });
    };

    let color_row = move |t: TypeEdit, c: ColorEdit| {
        let swatch_id = format!("filament-{}-swatch", c.key);
        let name_id = format!("filament-{}-name", c.key);
        let stock_id = format!("filament-{}-stock", c.key);
        let stock_id_for = stock_id.clone();
        view! {
            <div class="mt-2 flex flex-wrap items-center gap-2">
                <label for=swatch_id.clone() class="sr-only">
                    {move || format!("Swatch for {}", c.name.get())}
                </label>
                <input
                    id=swatch_id
                    type="color"
                    class="h-9 w-12 cursor-pointer rounded border border-[#3c1f08]/40 bg-white"
                    prop:value=move || c.hex.get()
                    on:input=move |ev| c.hex.set(event_target_value(&ev))
                />
                <label for=name_id.clone() class="sr-only">"Colour name"</label>
                <input
                    id=name_id
                    type="text"
                    maxlength="40"
                    placeholder="Colour name"
                    class="order-input min-w-0 flex-1"
                    prop:value=move || c.name.get()
                    on:input=move |ev| c.name.set(event_target_value(&ev))
                />
                <label for=stock_id_for class="flex items-center gap-1 text-sm font-semibold">
                    <input
                        id=stock_id
                        type="checkbox"
                        prop:checked=move || c.in_stock.get()
                        on:change=move |ev| c.in_stock.set(event_target_checked(&ev))
                    />
                    "in stock"
                </label>
                <button
                    type="button"
                    class="admin-tab"
                    on:click=move |_| t.colors.update(|cs| cs.retain(|x| x.key != c.key))
                >
                    "remove"
                </button>
            </div>
        }
    };

    let type_block = move |t: TypeEdit| {
        let name_id = format!("filament-type-{}", t.key);
        view! {
            <fieldset class="mt-3 rounded-xl border-2 border-[#3c1f08]/25 bg-white p-3">
                <div class="flex flex-wrap items-end gap-2">
                    <div class="min-w-0 flex-1">
                        <label for=name_id.clone() class="block text-sm font-bold">"Filament type"</label>
                        <input
                            id=name_id
                            type="text"
                            maxlength="40"
                            placeholder="PETG"
                            class="order-input mt-1"
                            prop:value=move || t.name.get()
                            on:input=move |ev| t.name.set(event_target_value(&ev))
                        />
                    </div>
                    <button
                        type="button"
                        class="admin-tab"
                        on:click=move |_| types.update(|ts| ts.retain(|x| x.key != t.key))
                    >
                        "remove type"
                    </button>
                </div>
                <For
                    each=move || t.colors.get()
                    key=|c| c.key
                    children=move |c| color_row(t, c)
                />
                <button
                    type="button"
                    class="hoksi-button compact mt-3"
                    on:click=move |_| {
                        t.colors.update(|cs| {
                            cs.push(keys.color(&FilamentColor {
                                name: String::new(),
                                hex: NEW_SWATCH.into(),
                                in_stock: true,
                            }));
                        });
                    }
                >
                    "+ add colour"
                </button>
            </fieldset>
        }
    };

    view! {
        <details class="hoksi-card mt-4 p-3 md:p-4" on:toggle=move |_| load()>
            <summary class="cursor-pointer text-lg font-black lowercase">"filaments"</summary>
            <form class="mt-2" on:submit=save>
                <p class="text-xs">
                    "The 3D print order form offers these colours, grouped by type. Untick in stock when a spool runs out: the colour stays here but leaves the form. Until a colour is in stock, the form asks for colours in words. Removing a type or colour takes effect when you save."
                </p>
                <For each=move || types.get() key=|t| t.key children=type_block />
                <div class="mt-3 flex flex-wrap items-center gap-3">
                    <button
                        type="button"
                        class="hoksi-button compact"
                        prop:disabled=move || state.get() != FormLoad::Ready
                        on:click=add_type
                    >
                        "+ add filament type"
                    </button>
                    <button
                        type="submit"
                        class="hoksi-button compact"
                        prop:disabled=move || busy.get() || state.get() != FormLoad::Ready
                    >
                        "save filaments"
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
