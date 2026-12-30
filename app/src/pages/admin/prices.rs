//! The studio's price list form.

use super::*;

/// A price as typed in the admin: "15" or "12,50".
pub(super) fn euro_input(cents: i64) -> String {
    if cents % 100 == 0 {
        (cents / 100).to_string()
    } else {
        format!("{},{:02}", cents / 100, (cents % 100).abs())
    }
}

/// The studio's price list: banners and add-ons, painted balls and 3D prints, shown on the Hoksi
/// Haus page and the order form, and used to fill in new invoices.
#[component]
pub(super) fn AdminPrices(ctx: Ctx) -> impl IntoView {
    use orders::api::PriceList;
    use orders::form::{BannerSize, PrintTier};

    // Text fields, in this order: 5 banner sizes, rush fee, details from, details to, ball from,
    // ornament from, 3 design fees, 3D print minimum, then the print costs: filament per kg,
    // printer per hour, hands-on time per hour. Ball and ornament may be left empty.
    const N: usize = 17;
    const OPTIONAL: [usize; 2] = [8, 9];
    let fields: [RwSignal<String>; N] = std::array::from_fn(|_| RwSignal::new(String::new()));
    let state = RwSignal::new(FormLoad::Closed);
    let busy = RwSignal::new(false);
    let message = RwSignal::new(String::new());
    let markup = RwSignal::new(String::new());
    let fill = move |p: &PriceList| {
        for (i, c) in p.banner_cents.iter().enumerate() {
            fields[i].set(euro_input(*c));
        }
        fields[5].set(euro_input(p.rush_fee_cents));
        fields[6].set(euro_input(p.detail_from_cents));
        fields[7].set(euro_input(p.detail_to_cents));
        fields[8].set(p.ball_from_cents.map(euro_input).unwrap_or_default());
        fields[9].set(p.ornament_from_cents.map(euro_input).unwrap_or_default());
        for (i, c) in p.design_fee_cents.iter().enumerate() {
            fields[10 + i].set(euro_input(*c));
        }
        fields[13].set(euro_input(p.print_minimum_cents));
        let r = p.rates();
        fields[14].set(euro_input(r.filament_cents_per_kg));
        fields[15].set(euro_input(r.machine_cents_per_hour));
        fields[16].set(euro_input(r.hands_on_cents_per_hour));
        markup.set(r.markup_percent.to_string());
    };

    let load = move || {
        if !state.get_untracked().wants_load() {
            return;
        }
        state.set(FormLoad::Loading);
        #[cfg(feature = "hydrate")]
        net::load_prices(ctx, fill, state, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (fill, ctx);
    };

    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        if state.get_untracked() != FormLoad::Ready {
            return;
        }
        let mut cents = [None::<i64>; N];
        for (i, f) in fields.iter().enumerate() {
            let text = f.get_untracked();
            if text.trim().is_empty() && OPTIONAL.contains(&i) {
                continue;
            }
            match parse_euro(&text) {
                Some(c) => cents[i] = Some(c),
                None => {
                    message.set("Check the prices: use numbers like 35 or 12,50.".into());
                    return;
                }
            }
        }
        let c = |i: usize| cents[i].unwrap_or_default();
        let Ok(markup_percent) = markup
            .get_untracked()
            .trim()
            .trim_end_matches('%')
            .trim()
            .parse::<i64>()
        else {
            message.set("Markup: use a whole number of percent, like 30.".into());
            return;
        };
        let list = PriceList {
            banner_cents: [c(0), c(1), c(2), c(3), c(4)],
            rush_fee_cents: c(5),
            detail_from_cents: c(6),
            detail_to_cents: c(7),
            ball_from_cents: cents[8],
            ornament_from_cents: cents[9],
            design_fee_cents: [c(10), c(11), c(12)],
            print_minimum_cents: c(13),
            print_rates: Some(orders::api::PrintRates {
                filament_cents_per_kg: c(14),
                machine_cents_per_hour: c(15),
                hands_on_cents_per_hour: c(16),
                markup_percent,
            }),
        };
        let problems = list.validate();
        if !problems.is_empty() {
            message.set(problems.join(" "));
            return;
        }
        #[cfg(feature = "hydrate")]
        net::save_price_list(ctx, list, fill, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = list;
    };

    let field = move |i: usize, label: String| {
        let id = format!("price-{i}");
        view! {
            <div>
                <label for=id.clone() class="block text-sm font-bold">{label}</label>
                <input
                    id=id
                    type="text"
                    inputmode="decimal"
                    class="order-input mt-1"
                    prop:value=move || fields[i].get()
                    on:input=move |ev| fields[i].set(event_target_value(&ev))
                />
            </div>
        }
    };

    view! {
        <details class="hoksi-card mt-4 p-3 md:p-4" on:toggle=move |_| load()>
            <summary class="cursor-pointer text-lg font-black lowercase">"prices"</summary>
            <form class="mt-2" on:submit=save>
                <p class="text-xs">
                    "Shown on the Hoksi Haus page and the order form, and used to fill in new invoices. Prices in euro, like 35 or 12,50. Saved invoices keep their own prices."
                </p>
                <h3 class="mt-3 font-black lowercase">"banners"</h3>
                <div class="mt-1 grid grid-cols-2 gap-3 sm:grid-cols-5">
                    {BannerSize::ALL
                        .iter()
                        .enumerate()
                        .map(|(i, s)| field(i, format!("{} ({})", s.code(), s.dimensions())))
                        .collect_view()}
                </div>
                <h3 class="mt-4 font-black lowercase">"add-ons"</h3>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-3">
                    {field(5, "Rush fee".into())}
                    {field(6, "Detailed characters or borders, from".into())}
                    {field(7, "Detailed characters or borders, to".into())}
                </div>
                <h3 class="mt-4 font-black lowercase">"painted balls and ornaments"</h3>
                <p class="text-xs">
                    "Leave empty to say the price is confirmed by email after the request."
                </p>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-2">
                    {field(8, "Painted balls, from".into())}
                    {field(9, "3D ornaments, from".into())}
                </div>
                <h3 class="mt-4 font-black lowercase">"custom 3D prints"</h3>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-4">
                    {PrintTier::CUSTOM
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            let size = t.label().split(' ').next().unwrap_or_default();
                            let from = if *t == PrintTier::Large { " (shown as \"from\")" } else { "" };
                            field(10 + i, format!("Design fee, {}{from}", size.to_lowercase()))
                        })
                        .collect_view()}
                    {field(13, "Minimum order".into())}
                </div>
                <h3 class="mt-4 font-black lowercase">"3D print costs"</h3>
                <p class="text-xs">
                    "Only on this page. They price a print from its sliced file: filament (plus 10% for purge and supports) and printer time, plus 10% for failed prints, plus hands-on time, then the markup, then the design fee."
                </p>
                <div class="mt-1 grid grid-cols-1 gap-3 sm:grid-cols-4">
                    {field(14, "Filament per kg".into())}
                    {field(15, "Printer per hour".into())}
                    {field(16, "Hands-on time per hour".into())}
                    <div>
                        <label for="price-markup" class="block text-sm font-bold">"Markup, percent"</label>
                        <input
                            id="price-markup"
                            type="text"
                            inputmode="numeric"
                            class="order-input mt-1"
                            prop:value=move || markup.get()
                            on:input=move |ev| markup.set(event_target_value(&ev))
                        />
                    </div>
                </div>
                <div class="mt-3 flex flex-wrap items-center gap-3">
                    <button
                        type="submit"
                        class="hoksi-button compact"
                        prop:disabled=move || busy.get() || state.get() != FormLoad::Ready
                    >
                        "save prices"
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
