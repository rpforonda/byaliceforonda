//! The admin calendar: which days orders hold.

use super::*;

/// Statuses that reserve the order's date (as the Worker counts them).
pub(super) fn holds_date(s: OrderStatus) -> bool {
    matches!(
        s,
        OrderStatus::Confirmed
            | OrderStatus::InProgress
            | OrderStatus::AwaitingFeedback
            | OrderStatus::Ready
    )
}

/// A month of orders by needed-by date, with days blocked by hand.
#[component]
pub(super) fn AdminCalendar(ctx: Ctx) -> impl IntoView {
    let orders = RwSignal::new(Vec::<AdminOrderSummary>::new());
    let blocked = RwSignal::new(Vec::<String>::new());
    let today = RwSignal::new(String::new());
    let month = RwSignal::new(None::<(i32, u32)>);
    let message = RwSignal::new(String::new());
    let busy = RwSignal::new(false);

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        ctx.reload.track();
        today.set(crate::components::calendar::local_today());
        net::load_calendar(ctx, orders, blocked, message);
    });

    let shown = move || month.get().or_else(|| month_of(&today.get()));
    let toggle = move |day: String, block: bool| {
        #[cfg(feature = "hydrate")]
        net::block_day(ctx, day, block, blocked, busy, message);
        #[cfg(not(feature = "hydrate"))]
        let _ = (day, block, busy);
    };

    view! {
        <section class="hoksi-card p-3 md:p-4" aria-labelledby="admin-calendar-heading">
            <div class="flex flex-wrap items-center justify-between gap-2">
                <h2 id="admin-calendar-heading" class="text-lg font-black lowercase">"calendar"</h2>
                <div class="flex items-center gap-2">
                    <button
                        type="button"
                        class="order-button-outline compact"
                        aria-label="Previous month"
                        on:click=move |_| { if let Some(m) = shown() { month.set(Some(shift_month(m, -1))) } }
                    >
                        "‹"
                    </button>
                    <p class="min-w-36 text-center font-bold" aria-live="polite">
                        {move || shown().map(month_title).unwrap_or_default()}
                    </p>
                    <button
                        type="button"
                        class="order-button-outline compact"
                        aria-label="Next month"
                        on:click=move |_| { if let Some(m) = shown() { month.set(Some(shift_month(m, 1))) } }
                    >
                        "›"
                    </button>
                </div>
            </div>
            <p class="mt-1 text-xs">
                "One order per day. Bold orders hold their day (confirmed or later); others are requests. Block a day when Alice is busy."
            </p>
            {move || shown().map(|(y, m)| {
                let t = today.get();
                let all = orders.get();
                let off = blocked.get();
                view! {
                    <div class="mt-3 overflow-x-auto">
                        <table class="admin-calendar">
                            <caption class="sr-only">{format!("Orders in {}", month_title((y, m)))}</caption>
                            <thead>
                                <tr>{WEEKDAYS.iter().map(|d| view! { <th scope="col">{*d}</th> }).collect_view()}</tr>
                            </thead>
                            <tbody>
                                {month_weeks(y, m)
                                    .into_iter()
                                    .map(|week| view! {
                                        <tr>
                                            {week
                                                .into_iter()
                                                .map(|cell| match cell {
                                                    None => view! { <td class="empty"></td> }.into_any(),
                                                    Some(day) => {
                                                        let on_day: Vec<AdminOrderSummary> = all
                                                            .iter()
                                                            .filter(|o| o.needed_by == day && o.status != OrderStatus::Cancelled)
                                                            .cloned()
                                                            .collect();
                                                        let is_blocked = off.contains(&day);
                                                        let past = day.as_str() < t.as_str();
                                                        let held = on_day.iter().any(|o| holds_date(o.status));
                                                        let n = day[8..].trim_start_matches('0').to_string();
                                                        let label = day_label(&day);
                                                        let d2 = day.clone();
                                                        view! {
                                                            <td
                                                                class:past=past
                                                                class:blocked=is_blocked
                                                                class:held=held
                                                                aria-label=label
                                                            >
                                                                <span class="admin-calendar-day">{n}</span>
                                                                {on_day
                                                                    .into_iter()
                                                                    .map(|o| {
                                                                        let number = o.order_number.clone();
                                                                        let strong = holds_date(o.status);
                                                                        view! {
                                                                            <button
                                                                                type="button"
                                                                                class="admin-calendar-order"
                                                                                class:font-black=strong
                                                                                title=format!("{} · {} · {}", o.order_number, o.name, status_name(o.status))
                                                                                on:click=move |_| ctx.selected.set(Some(number.clone()))
                                                                            >
                                                                                {o.name.split_whitespace().next().unwrap_or("").to_string()}
                                                                                <span class="sr-only">{format!(" {} ({})", o.order_number, status_name(o.status))}</span>
                                                                            </button>
                                                                        }
                                                                    })
                                                                    .collect_view()}
                                                                {is_blocked.then(|| view! { <span class="admin-calendar-note">"blocked"</span> })}
                                                                {(!past).then(|| view! {
                                                                    <button
                                                                        type="button"
                                                                        class="admin-calendar-toggle"
                                                                        prop:disabled=move || busy.get()
                                                                        aria-label=format!("{} {}", if is_blocked { "Unblock" } else { "Block" }, day_label(&d2))
                                                                        on:click={
                                                                            let d3 = d2.clone();
                                                                            move |_| toggle(d3.clone(), !is_blocked)
                                                                        }
                                                                    >
                                                                        {if is_blocked { "unblock" } else { "block" }}
                                                                    </button>
                                                                })}
                                                            </td>
                                                        }
                                                        .into_any()
                                                    }
                                                })
                                                .collect_view()}
                                        </tr>
                                    })
                                    .collect_view()}
                            </tbody>
                        </table>
                    </div>
                }
            })}
            <p class="mt-2 text-sm font-semibold" role="status" aria-live="polite">{move || message.get()}</p>
        </section>
    }
}
