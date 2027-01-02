//! An order's signed agreement and its invoice.

use super::*;

/// The signed sales agreement: who signed, when, and how.
#[component]
pub(super) fn Agreement(d: DetailCtx) -> impl IntoView {
    move || {
        d.detail.get().map(|o| {
            let body = match o.signature.clone() {
                Some(sig) => view! {
                    <p class="mt-1 text-sm">
                        {format!(
                            "Signed by {} on {} ({}), approving {}.",
                            sig.name,
                            fmt_date_time(&sig.signed_at),
                            match sig.mode {
                                orders::api::SignatureMode::Drawn => "drawn",
                                orders::api::SignatureMode::Typed => "typed",
                            },
                            sig.proof_id
                                .map(|id| crate::pages::order_status::proof_name(&o.view.proofs, id))
                                .unwrap_or_else(|| "a proof".into()),
                        )}
                    </p>
                    <div class="signature-box mt-2">
                        <SignatureShown sig=sig />
                    </div>
                }
                .into_any(),
                None => view! {
                    <p class="mt-1 text-sm">
                        "Not signed yet. The customer signs when they approve a proof."
                    </p>
                }
                .into_any(),
            };
            view! {
                <section class="hoksi-card mt-4 p-4 md:p-5">
                    <h3 class="text-lg font-black lowercase">"sales agreement"</h3>
                    {body}
                    <p class="mt-2 text-sm">
                        "The customer may cancel any time before signing, and within 14 days after signing, until the order is delivered."
                    </p>
                </section>
            }
        })
    }
}

#[cfg(feature = "hydrate")]
const SIGN_AGAIN: &str = "The customer signed for another price. Saving this one takes the \
    signature back, and the customer has to sign again. Only 3D print orders show the price on \
    the customer's page: for other orders, send a message with the new price. Save anyway?";

#[cfg(feature = "hydrate")]
const SEND_AGAIN: &str = "This invoice was handed to the email service before. The customer may \
    have it even if there's no hidden copy in the studio's inbox, and sending again would give \
    them a second one. Send it again?";

/// Whether saving `items` means that the customer has to sign the order again.
#[cfg(feature = "hydrate")]
fn undoes_signature(d: DetailCtx, items: &[InvoiceItem]) -> bool {
    d.detail.with_untracked(|o| {
        o.as_ref().is_some_and(|o| {
            o.signature.is_some()
                && !matches!(
                    o.view.status,
                    OrderStatus::Completed | OrderStatus::Cancelled
                )
                && orders::api::price_needs_new_signature(&o.invoice_items, items)
        })
    })
}

/// One editable invoice line: description, quantity, unit price (as typed).
#[derive(Clone, Default)]
pub(super) struct Line {
    pub(super) description: RwSignal<String>,
    pub(super) quantity: RwSignal<String>,
    pub(super) price: RwSignal<String>,
}

impl Line {
    fn from(item: &InvoiceItem) -> Self {
        Line {
            description: RwSignal::new(item.description.clone()),
            quantity: RwSignal::new(item.quantity.to_string()),
            price: RwSignal::new(
                fmt_euro(item.unit_price_cents)
                    .trim_end_matches(" €")
                    .to_string(),
            ),
        }
    }
    fn blank() -> Self {
        Line {
            description: RwSignal::new(String::new()),
            quantity: RwSignal::new("1".into()),
            price: RwSignal::new(String::new()),
        }
    }
    /// Blank lines are skipped; anything else must parse.
    fn item(&self) -> Result<Option<InvoiceItem>, String> {
        let description = self.description.get_untracked().trim().to_string();
        let price = self.price.get_untracked();
        if description.is_empty() && price.trim().is_empty() {
            return Ok(None);
        }
        let quantity = self
            .quantity
            .get_untracked()
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("Check the quantity of \"{description}\"."))?;
        let unit_price_cents =
            parse_euro(&price).ok_or_else(|| format!("Check the price of \"{description}\"."))?;
        Ok(Some(InvoiceItem {
            description,
            quantity,
            unit_price_cents,
        }))
    }
}

#[component]
pub(super) fn Invoice(d: DetailCtx) -> impl IntoView {
    let (start, suggested) = d
        .detail
        .with_untracked(|o| {
            o.as_ref()
                .map(|o| (o.invoice_items.clone(), o.suggested_items.clone()))
        })
        .unwrap_or_default();
    // The lines stay as typed when the rest of the page is refreshed, so what they were edited from
    // is kept with them: a save is refused if the prices or the signature changed since.
    #[cfg(feature = "hydrate")]
    let based_on = StoredValue::new(
        d.detail
            .with_untracked(|o| o.as_ref().map(|o| o.agreement.clone()))
            .unwrap_or_default(),
    );
    // Nothing saved yet: start from the price list (banner size, rush fee) for the admin to check.
    let from_list = start.is_empty() && !suggested.is_empty();
    let lines = RwSignal::new(if !start.is_empty() {
        start.iter().map(Line::from).collect()
    } else if from_list {
        suggested.iter().map(Line::from).collect()
    } else {
        vec![Line::blank()]
    });
    let message = RwSignal::new(String::new());

    // Custom 3D prints: price the print from its print proof (the sliced file's numbers).
    let is_print =
        d.detail.with_untracked(|o| o.as_ref().map(|o| o.view.kind)) == Some(OrderKind::Print3d);
    let tier = d.detail.with_untracked(|o| {
        o.as_ref()
            .and_then(|o| orders::form::PrintTier::from_print_size(&o.print_size))
    });
    // The newest print proof on the order.
    let latest_print = move || {
        d.detail.with(|o| {
            o.as_ref()
                .and_then(|o| o.view.proofs.iter().rev().find_map(|p| p.print))
        })
    };
    let hands_on = RwSignal::new(orders::api::DEFAULT_HANDS_ON_MINUTES.to_string());
    let reorder = RwSignal::new(false);
    let prices: RwSignal<Option<orders::api::PriceList>> = RwSignal::new(None);
    let prices_state = RwSignal::new(FormLoad::Closed);
    let load_prices = move || {
        let starts = prices_state.try_update(FormLoad::begin) == Some(true);
        #[cfg(feature = "hydrate")]
        if starts {
            net::load_prices(
                d.page,
                move |p| prices.set(Some(p.clone())),
                prices_state,
                message,
            );
        }
        #[cfg(not(feature = "hydrate"))]
        let _ = starts;
    };
    let fill_print = move || {
        let Some(proof) = untrack(latest_print) else {
            message.set("Upload the sliced G-code as a proof first.".into());
            return;
        };
        let Some(list) = prices.get_untracked() else {
            // Loads it again if that failed.
            load_prices();
            message.set("The price list is still loading. Try again in a moment.".into());
            return;
        };
        let Some(minutes) = hands_on
            .get_untracked()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|m| *m <= orders::api::MAX_HANDS_ON_MINUTES)
        else {
            message.set(format!(
                "Hands-on minutes: use a whole number up to {}.",
                orders::api::MAX_HANDS_ON_MINUTES
            ));
            return;
        };
        let quote = list.print_quote(
            tier,
            proof.grams(),
            u64::from(proof.seconds),
            minutes,
            reorder.get_untracked(),
        );
        lines.update(|v| {
            v.retain(|l| {
                let text = l.description.get_untracked();
                let blank = text.trim().is_empty() && l.price.get_untracked().trim().is_empty();
                !blank && !text.starts_with("3D print") && !text.starts_with("Design fee")
            });
            let mut filled: Vec<Line> = quote.iter().map(Line::from).collect();
            filled.append(v);
            *v = filled;
        });
        let mut msg = "Filled in from the sliced file, not saved yet. Check the lines and save prices: the customer sees them with the print proof and can approve it once they're saved.".to_string();
        if let Some(t) = tier
            && u64::from(proof.seconds) > u64::from(t.max_hours()) * 3600
        {
            msg.push_str(&format!(
                " The print takes longer than the {} h limit for a {} piece.",
                t.max_hours(),
                t.size_word()
            ));
        }
        message.set(msg);
    };
    #[cfg(feature = "hydrate")]
    if is_print {
        load_prices();
        // A print proof was just uploaded: price it as soon as the list is here.
        Effect::new(move |_| {
            if d.prints_uploaded.get() > 0 && prices.with(Option::is_some) {
                untrack(fill_print);
            }
        });
    }

    let collect = move || -> Result<Vec<InvoiceItem>, String> {
        let mut items = Vec::new();
        for l in lines.get_untracked() {
            if let Some(i) = l.item()? {
                items.push(i);
            }
        }
        let problems = orders::api::validate_invoice_items(&items);
        if !problems.is_empty() {
            return Err(problems.join(" "));
        }
        Ok(items)
    };
    let total = move || {
        let cents: i64 = lines
            .get()
            .iter()
            .filter_map(|l| {
                let q = l.quantity.get().trim().parse::<i64>().ok()?;
                Some(q * parse_euro(&l.price.get())?)
            })
            .sum();
        fmt_euro(cents)
    };
    let save = move |ev: leptos::ev::SubmitEvent| {
        ev.prevent_default();
        match collect() {
            Err(e) => message.set(e),
            Ok(items) => {
                #[cfg(feature = "hydrate")]
                if !undoes_signature(d, &items) || confirm(SIGN_AGAIN) {
                    net::save_prices(d, items, based_on, message);
                } else {
                    message.set("Not saved.".into());
                }
                #[cfg(not(feature = "hydrate"))]
                let _ = items;
            }
        }
    };
    let send = move |_| {
        #[cfg(feature = "hydrate")]
        {
            let sent_before = d
                .detail
                .with_untracked(|o| o.as_ref().is_some_and(|o| o.invoice_sent_at.is_some()));
            let question = if sent_before {
                SEND_AGAIN
            } else {
                "Email the invoice PDF to the customer now?"
            };
            if confirm(question) {
                net::send_invoice(d, message);
            }
        }
    };

    view! {
        <form class="hoksi-card mt-4 p-4 md:p-5" on:submit=save>
            <h3 class="text-lg font-black lowercase">"invoice"</h3>
            <p class="mt-1 text-xs">
                "Prices go on the invoice PDF (invoice number = order number). It's emailed to the customer automatically once they sign and prices are saved, and again when they sign a second time. Another total after they signed needs a new signature. Prices like 35 or 12,50."
            </p>
            {from_list.then(|| view! {
                <p class="mt-1 text-xs font-bold">
                    "Filled in from the price list, not saved yet. Add any details or delivery, then save prices."
                </p>
            })}
            {is_print.then(|| view! {
                <div class="mt-3 rounded-xl border-2 border-[#3c1f08]/25 p-3">
                    <h4 class="font-black lowercase">"price from the sliced file"</h4>
                    <p class="mt-1 text-xs">
                        {move || match latest_print() {
                            Some(p) => format!("Print proof: {}.", p.summary()),
                            None => "Upload PrusaSlicer's .gcode or .bgcode as a proof above to price the print.".to_string(),
                        }}
                    </p>
                    <div class="mt-2 flex flex-wrap items-end gap-3">
                        <div>
                            <label for="hands-on" class="block text-sm font-bold">"Hands-on minutes"</label>
                            <input
                                id="hands-on"
                                type="text"
                                inputmode="numeric"
                                class="order-input mt-1 w-24"
                                prop:value=move || hands_on.get()
                                on:input=move |ev| hands_on.set(event_target_value(&ev))
                            />
                        </div>
                        <label class="flex items-center gap-2 text-sm font-bold">
                            <input
                                type="checkbox"
                                prop:checked=move || reorder.get()
                                on:change=move |ev| reorder.set(event_target_checked(&ev))
                            />
                            "Reorder (no design fee)"
                        </label>
                        <button
                            type="button"
                            class="order-button-outline compact"
                            prop:disabled=move || latest_print().is_none()
                            on:click=move |_| fill_print()
                        >
                            "fill in the price"
                        </button>
                    </div>
                </div>
            })}
            <table class="admin-invoice mt-3 w-full text-sm">
                <thead>
                    <tr>
                        <th scope="col">"Item"</th>
                        <th scope="col" class="w-16">"Qty"</th>
                        <th scope="col" class="w-28">"Unit price €"</th>
                        <th scope="col" class="w-10"><span class="sr-only">"Remove"</span></th>
                    </tr>
                </thead>
                <tbody>
                    {move || lines
                        .get()
                        .into_iter()
                        .enumerate()
                        .map(|(i, l)| view! {
                            <tr>
                                <td>
                                    <input
                                        type="text"
                                        class="order-input"
                                        aria-label=format!("Item {}", i + 1)
                                        maxlength=orders::api::MAX_INVOICE_DESCRIPTION_CHARS.to_string()
                                        prop:value=move || l.description.get()
                                        on:input=move |ev| l.description.set(event_target_value(&ev))
                                    />
                                </td>
                                <td>
                                    <input
                                        type="text"
                                        inputmode="numeric"
                                        class="order-input"
                                        aria-label=format!("Quantity, item {}", i + 1)
                                        prop:value=move || l.quantity.get()
                                        on:input=move |ev| l.quantity.set(event_target_value(&ev))
                                    />
                                </td>
                                <td>
                                    <input
                                        type="text"
                                        inputmode="decimal"
                                        class="order-input"
                                        aria-label=format!("Unit price, item {}", i + 1)
                                        prop:value=move || l.price.get()
                                        on:input=move |ev| l.price.set(event_target_value(&ev))
                                    />
                                </td>
                                <td>
                                    <button
                                        type="button"
                                        class="order-button-outline compact"
                                        aria-label=format!("Remove item {}", i + 1)
                                        on:click=move |_| lines.update(|v| { v.remove(i); })
                                    >
                                        "×"
                                    </button>
                                </td>
                            </tr>
                        })
                        .collect_view()}
                </tbody>
            </table>
            <div class="mt-2 flex flex-wrap items-center justify-between gap-3">
                <button
                    type="button"
                    class="order-button-outline compact"
                    prop:disabled=move || lines.with(|v| v.len() >= orders::api::MAX_INVOICE_ITEMS)
                    on:click=move |_| lines.update(|v| v.push(Line::blank()))
                >
                    "+ add line"
                </button>
                <p class="font-bold">"Total " {total}</p>
            </div>
            <div class="mt-3 flex flex-wrap gap-3">
                <button type="submit" class="hoksi-button compact" prop:disabled=move || d.busy.get()>
                    "save prices"
                </button>
                <button
                    type="button"
                    class="order-button-outline"
                    prop:disabled=move || d.busy.get()
                    on:click=send
                >
                    "send invoice now"
                </button>
            </div>
            <p class="mt-2 text-sm">
                {move || d.detail.with(|o| match o.as_ref().and_then(|o| o.invoice_sent_at.clone()) {
                    Some(at) => format!(
                        "Last handed to the email service {}. A hidden copy in the studio's inbox means that it went out. Without one, ask the customer before you send again.",
                        fmt_date_time(&at),
                    ),
                    None => "Not emailed yet.".to_string(),
                })}
            </p>
            <p class="mt-1 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
        </form>
    }
}
