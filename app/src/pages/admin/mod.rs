//! `/admin`, in three tabs: orders (the list and each order's details, plus the calendar of
//! blocked days, the price list, the filaments in stock and the Hoksi Haus gallery), the
//! collaboration inquiries (`admin_inquiries.rs`) and creator analytics (`admin_analytics.rs`).
//! Encryption key rotation sits under every tab.
//!
//! Cloudflare Access protects `/admin` and `/api/admin/*` at the edge; this page only calls the
//! admin API (the Access cookie goes along same-origin). Any 401/403 shows the sign-in note and
//! nothing else. Never linked from the nav; `noindex`, so the sitemap leaves it out.
//! The prerendered page shows "Loading orders…"; everything else happens after hydration.

use crate::components::calendar::{
    WEEKDAYS, day_label, month_of, month_title, month_weeks, shift_month,
};
use crate::components::confirm_popover::ConfirmPopover;
use crate::components::model_viewer::ModelViewer;
use crate::components::proof_image::ProofImage;
use crate::components::signature::SignatureShown;
use crate::pages::admin_analytics::AnalyticsPanel;
use crate::pages::admin_inquiries::{InquiriesPanel, KeyRotation};
use crate::pages::order_status::{
    MessageList, fmt_date, fmt_date_time, order_rows, proof_state_class,
};
use crate::requests::Newest;
use crate::seo::{PageMeta, use_title};
use leptos::prelude::*;
use orders::api::{
    AdminOrderDetail, AdminOrderSummary, InvoiceItem, OrderStatus, ProofState, fmt_euro, parse_euro,
};
use orders::form::OrderKind;

mod calendar;
mod filaments;
mod gallery;
mod invoice;
#[cfg(feature = "hydrate")]
pub(crate) mod net;
mod order;
mod prices;
#[cfg(feature = "hydrate")]
mod shrink;

use calendar::*;
use filaments::*;
use gallery::*;
use invoice::*;
use order::*;
use prices::*;

pub fn meta() -> PageMeta {
    PageMeta::new(
        "/admin",
        "Admin | Alice Foronda",
        "Orders and inquiries admin.",
    )
    .noindex()
}

pub(crate) const DENIED: &str =
    "You need to sign in through Cloudflare Access to see orders and inquiries.";

/// Which list the page shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Orders,
    Inquiries,
    Analytics,
}

/// Short status names for the studio.
fn status_name(s: OrderStatus) -> &'static str {
    match s {
        OrderStatus::Received => "Received",
        OrderStatus::Confirmed => "Confirmed",
        OrderStatus::InProgress => "In progress",
        OrderStatus::AwaitingFeedback => "Awaiting feedback",
        OrderStatus::Ready => "Ready",
        OrderStatus::Completed => "Completed",
        OrderStatus::Cancelled => "Cancelled",
    }
}

fn proof_state_name(s: ProofState) -> &'static str {
    match s {
        ProofState::Pending => "Waiting for the customer",
        ProofState::Approved => "Approved",
        ProofState::ChangesRequested => "Changes requested",
    }
}

fn kind_short(k: OrderKind) -> &'static str {
    match k {
        OrderKind::Banner => "Banner",
        OrderKind::PaintedBall => "Ball",
        OrderKind::Print3d => "3D print",
        OrderKind::Custom => "Custom art",
    }
}

/// 1234567 → "1.2 MB", 81234 → "82 KB".
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
fn fmt_bytes(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.1} MB", n as f64 / 1_000_000.0)
    } else {
        format!("{} KB", n.div_ceil(1000))
    }
}

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum ListState {
    Loading,
    Loaded(Vec<AdminOrderSummary>),
    Failed(String),
}

/// Where a settings form (prices, filaments, gallery) stands. It can be saved only once what's
/// stored is on it: saving an empty form would replace the stored list with nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
enum FormLoad {
    /// Not opened yet.
    Closed,
    Loading,
    Ready,
    Failed,
}

impl FormLoad {
    /// The form was opened, or "try again" pressed. `true` when that starts loading it: the first
    /// time, and after a failure.
    fn begin(&mut self) -> bool {
        let starts = matches!(self, FormLoad::Closed | FormLoad::Failed);
        if starts {
            *self = FormLoad::Loading;
        }
        starts
    }

    /// Whether the form shows what's stored, so that it can be changed and saved.
    fn is_ready(self) -> bool {
        self == FormLoad::Ready
    }
}

/// "try again", while a settings form couldn't be loaded.
#[component]
fn RetryLoad(state: RwSignal<FormLoad>, load: impl Fn() + Copy + Send + 'static) -> impl IntoView {
    move || {
        (state.get() == FormLoad::Failed).then(|| {
            view! {
                <button type="button" class="order-button-outline compact" on:click=move |_| load()>
                    "try again"
                </button>
            }
        })
    }
}

/// Shared by the page's parts. All signals, so it is `Copy`.
#[derive(Clone, Copy)]
pub struct Ctx {
    /// An admin call answered 401/403.
    pub(crate) denied: RwSignal<bool>,
    pub(crate) tab: RwSignal<Tab>,
    filter: RwSignal<String>,
    list: RwSignal<ListState>,
    /// The newest list request: an answer to an older one (another filter) is ignored.
    #[cfg_attr(not(feature = "hydrate"), allow(dead_code))]
    list_request: StoredValue<Newest>,
    /// The open order's number.
    selected: RwSignal<Option<String>>,
    /// Polite announcements for screen readers.
    pub(crate) notice: RwSignal<String>,
    /// Bumped to reload the list (e.g. after a status change).
    reload: RwSignal<u32>,
}

/// Copies the customer's contact details (order number, name, email, phone, address) for a reply
/// written in your own mail app. Nothing is sent from the site.
#[component]
pub(crate) fn CopyContact(text: String) -> impl IntoView {
    let copied = RwSignal::new(false);
    let _text = text.clone();
    let on_click = move |_| {
        #[cfg(feature = "hydrate")]
        {
            let text = _text.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let Some(w) = web_sys::window() else { return };
                let p = w.navigator().clipboard().write_text(&text);
                if wasm_bindgen_futures::JsFuture::from(p).await.is_ok() {
                    copied.set(true);
                    gloo_timers::callback::Timeout::new(2000, move || copied.set(false)).forget();
                }
            });
        }
    };
    view! {
        <button type="button" class="hoksi-button compact mt-3" on:click=on_click>
            {move || if copied.get() { "copied" } else { "copy contact details" }}
        </button>
    }
}

#[component]
pub fn Page() -> impl IntoView {
    use_title(&meta());
    let ctx = Ctx {
        denied: RwSignal::new(false),
        tab: RwSignal::new(Tab::Orders),
        filter: RwSignal::new(String::new()),
        list: RwSignal::new(ListState::Loading),
        list_request: StoredValue::new(Newest::default()),
        selected: RwSignal::new(None),
        notice: RwSignal::new(String::new()),
        reload: RwSignal::new(0),
    };

    // Back from connecting a platform (`/admin/?view=analytics`): open that tab.
    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        let search = web_sys::window()
            .and_then(|w| w.location().search().ok())
            .unwrap_or_default();
        if search.contains("view=analytics") {
            ctx.tab.set(Tab::Analytics);
        }
    });

    #[cfg(feature = "hydrate")]
    Effect::new(move |_| {
        if ctx.tab.get() != Tab::Orders {
            return;
        }
        let filter = ctx.filter.get();
        ctx.reload.track();
        net::load_list(ctx, filter);
    });

    view! {
        <section class="text-[#3c1f08]">
            <div class="page-shell py-10 md:py-14">
                <p class="sr-only" role="status" aria-live="polite">{move || ctx.notice.get()}</p>
                {move || {
                    if ctx.denied.get() {
                        view! {
                            <p class="hoksi-card mx-auto max-w-lg p-6 text-center font-semibold" role="alert">
                                {DENIED}
                            </p>
                        }
                        .into_any()
                    } else {
                        view! {
                            <h1 class="fluid-text-2xl-3xl text-center text-2xl font-black lowercase tracking-[0.04em] md:text-3xl">
                                "admin"
                            </h1>
                            <TabSwitch ctx=ctx />
                            <div class="mx-auto mt-6 max-w-4xl">
                                {move || match ctx.tab.get() {
                                    Tab::Inquiries => view! { <InquiriesPanel ctx=ctx /> }.into_any(),
                                    Tab::Analytics => view! { <AnalyticsPanel ctx=ctx /> }.into_any(),
                                    Tab::Orders => match ctx.selected.get() {
                                        Some(number) => view! { <Detail ctx=ctx number=number /> }.into_any(),
                                        None => view! { <OrderList ctx=ctx /> }.into_any(),
                                    },
                                }}
                            </div>
                            <KeyRotation ctx=ctx />
                        }
                        .into_any()
                    }
                }}
            </div>
        </section>
    }
}

/// Orders | inquiries | analytics.
#[component]
fn TabSwitch(ctx: Ctx) -> impl IntoView {
    let tab = move |t: Tab, label: &'static str| {
        view! {
            <button
                type="button"
                class="admin-tab"
                aria-pressed=move || if ctx.tab.get() == t { "true" } else { "false" }
                on:click=move |_| ctx.tab.set(t)
            >
                {label}
            </button>
        }
    };
    view! {
        <div class="mt-4 flex justify-center gap-2" role="group" aria-label="Show">
            {tab(Tab::Orders, "orders")}
            {tab(Tab::Inquiries, "inquiries")}
            {tab(Tab::Analytics, "analytics")}
        </div>
    }
}

// ---------- list ----------

#[component]
fn OrderList(ctx: Ctx) -> impl IntoView {
    view! {
        <AdminCalendar ctx=ctx />
        <AdminPrices ctx=ctx />
        <AdminFilaments ctx=ctx />
        <AdminGallery ctx=ctx />
        <div class="mt-6 flex flex-wrap items-end justify-between gap-3">
            <div>
                <label for="status-filter" class="block text-sm font-bold">"Show"</label>
                <select
                    id="status-filter"
                    class="order-input mt-1 w-auto"
                    prop:value=move || ctx.filter.get()
                    on:change=move |ev| ctx.filter.set(event_target_value(&ev))
                >
                    <option value="">"All orders"</option>
                    {OrderStatus::ALL
                        .into_iter()
                        .map(|s| view! { <option value=s.as_str()>{status_name(s)}</option> })
                        .collect_view()}
                </select>
            </div>
            <button type="button" class="order-button-outline" on:click=move |_| ctx.reload.update(|n| *n += 1)>
                "Refresh"
            </button>
        </div>
        <div class="mt-4">
            {move || match ctx.list.get() {
                ListState::Loading => view! {
                    <p class="hoksi-card p-5 text-center font-semibold" role="status">"Loading orders…"</p>
                }
                .into_any(),
                ListState::Failed(msg) => view! {
                    <p class="hoksi-card p-5 text-center font-semibold" role="alert">{msg}</p>
                }
                .into_any(),
                ListState::Loaded(orders) if orders.is_empty() => view! {
                    <p class="hoksi-card p-5 text-center">"No orders here."</p>
                }
                .into_any(),
                ListState::Loaded(orders) => view! { <OrderTable ctx=ctx orders=orders /> }.into_any(),
            }}
        </div>
    }
}

#[component]
fn OrderTable(ctx: Ctx, orders: Vec<AdminOrderSummary>) -> impl IntoView {
    let count = orders.len();
    view! {
        <div class="hoksi-card overflow-x-auto p-3 md:p-4">
            <table class="admin-table w-full text-left text-sm">
                <caption class="sr-only">{format!("Orders, newest first ({count})")}</caption>
                <thead>
                    <tr class="border-b-2 border-[#3c1f08]/25 text-xs uppercase tracking-[0.12em]">
                        <th scope="col">"number"</th>
                        <th scope="col">"kind"</th>
                        <th scope="col">"name"</th>
                        <th scope="col">"needed by"</th>
                        <th scope="col">"rush"</th>
                        <th scope="col">"status"</th>
                    </tr>
                </thead>
                <tbody>
                    {orders
                        .into_iter()
                        .map(|o| {
                            let number = o.order_number.clone();
                            view! {
                                <tr class="border-b border-[#3c1f08]/15 last:border-0">
                                    <th scope="row">
                                        <button
                                            type="button"
                                            class="font-black underline underline-offset-2"
                                            on:click=move |_| ctx.selected.set(Some(number.clone()))
                                        >
                                            {o.order_number.clone()}
                                        </button>
                                    </th>
                                    <td>{kind_short(o.kind)}</td>
                                    <td>{o.name}</td>
                                    <td class="whitespace-nowrap">{fmt_date(&o.needed_by)}</td>
                                    <td>{if o.rush { "Rush" } else { "" }}</td>
                                    <td>
                                        <span class=format!("order-badge status-{}", o.status.as_str())>
                                            {status_name(o.status)}
                                        </span>
                                    </td>
                                </tr>
                            }
                        })
                        .collect_view()}
                </tbody>
            </table>
        </div>
    }
}

/// The browser's own confirmation dialog.
#[cfg(feature = "hydrate")]
pub(crate) fn confirm(text: &str) -> bool {
    window().confirm_with_message(text).unwrap_or(false)
}

#[cfg(test)]
mod reviewer_form_load {
    use super::FormLoad;

    #[test]
    fn save_is_never_enabled_before_success_and_failed_load_can_retry() {
        let mut state = FormLoad::Closed;
        assert!(!state.is_ready());
        assert!(state.begin());
        assert_eq!(state, FormLoad::Loading);
        assert!(!state.is_ready());
        assert!(!state.begin());
        state = FormLoad::Failed;
        assert!(!state.is_ready());
        assert!(state.begin());
        assert_eq!(state, FormLoad::Loading);
        assert!(!state.is_ready());
        state = FormLoad::Ready;
        assert!(state.is_ready());
        assert!(!state.begin());
        assert!(state.is_ready());
    }
}
